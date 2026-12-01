//! The player's car: body and wheels baked from `car.tscn.tapn` into a few merged parts, plus the soft ground shadow under it.

use crate::batches::Vertex;
use crate::frame::{COLOR, DEPTH};
use crate::texture::upload_rgba8;
use assets::scene::Scene;
use assets::texture::Texture;
use bytemuck::{cast_slice, Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use std::cell::Cell;

/// One draw: every triangle of the car that shares a texture, colour and kind, already posed in car space.
/// A wheel part keeps its pre-pose normal's y in `Vertex::color[3]`, which is how the shader finds the flat caps.
pub struct CarPart {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub texture: Option<Texture>,
    pub color: [f32; 4],
    pub wheel: bool,
    /// Which `CarSource::wheels` entry a wheel part belongs to; its vertices sit around that wheel's hub.
    pub wheel_index: usize,
}

/// Where one wheel's hub rests in car space and how big its tyre is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelMount {
    pub hub: [f32; 3],
    pub radius: f32,
    pub width: f32,
    pub front: bool,
}

pub struct CarSource {
    pub parts: Vec<CarPart>,
    pub wheels: Vec<WheelMount>,
}

/// The car spec's wheel numbers (`scripts/car.gd` `_relocate_wheels`): each wheel goes to (+-track/2, scene hub y + drop, +-wheelbase/2).
/// `drop_*` is how far the hub rests below the scene's mount (spring travel less the static sag), per axle.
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

/// Builds the car for the body node `body` (e.g. `TheBeastBody`) and the four wheels sized and placed by `spec`; `load` fetches a texture by its `res://`-less path.
pub fn from_scene(scene: &Scene, body: &str, spec: &WheelSpec, mut load: impl FnMut(&str) -> Option<Texture>) -> Result<CarSource, String> {
    let prefix = format!("{body}/");
    let mut keys: Vec<(Option<String>, [u32; 4], Option<usize>)> = Vec::new();
    let mut wheels: Vec<WheelMount> = Vec::new();
    let mut parts: Vec<CarPart> = Vec::new();
    let mut body_dir = String::new();
    let mut found = false;
    for node in scene.nodes.iter().filter(|n| n.path == body || n.path.starts_with(&prefix)) {
        found = true;
        if let Some(dir) = node.materials.first().and_then(|&m| texture_of(&scene.materials[m as usize])).and_then(|t| t.rsplit_once('/').map(|d| d.0.to_string())) {
            body_dir = dir;
        }
    }
    if !found {
        return Err(format!("car scene has no body node {body}"));
    }
    for node in &scene.nodes {
        let wheel = node.path.starts_with("Wheel") && node.path.ends_with("/Tire");
        let wing = node.path.rsplit('/').next().is_some_and(|n| n.contains("_aero"));
        if !(wheel || node.path == body || node.path.starts_with(&prefix)) || node.mesh < 0 || wing {
            continue;
        }
        let m = node.mesh as usize;
        let wheel_index = wheel.then(|| {
            let (front, right) = (node.transform[11] < 0.0, node.transform[9] > 0.0);
            let (width, drop) = if front { (spec.width_front, spec.drop_front) } else { (spec.width_rear, spec.drop_rear) };
            let hub = [if right { 0.5 } else { -0.5 } * spec.track, node.transform[10] as f32 + drop, if front { -0.5 } else { 0.5 } * spec.wheelbase];
            let mount = WheelMount { hub, radius: spec.radius, width, front };
            wheels.iter().position(|w| *w == mount).unwrap_or_else(|| {
                wheels.push(mount);
                wheels.len() - 1
            })
        });
        for (s, surface) in scene.meshes[m].iter().enumerate() {
            let material = &scene.materials[node.materials.get(s).copied().unwrap_or(surface.material).max(0) as usize];
            let mut tex = texture_of(material);
            if wheel {
                tex = Some(format!("{body_dir}/wheel.png")).filter(|_| !body_dir.is_empty()).or(tex);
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
            let (radial, height) = tyre_size(&pos);
            let (rs, hs) = (spec.radius / radial, wheel_index.map_or(1.0, |w| wheels[w].width / height));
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
    Ok(CarSource { parts, wheels })
}

const CELL: usize = 256;

/// Level-0 RGBA8 pixels of a texture (the file may hold RGB8 and a mip chain).
fn base_rgba(t: &Texture) -> Vec<u8> {
    let (w, h) = (t.width.max(0) as usize, t.height.max(0) as usize);
    let rgb = t.pixels.len() < w * h * 4;
    if rgb {
        t.pixels.chunks_exact(3).take(w * h).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
    } else {
        t.pixels[..w * h * 4].to_vec()
    }
}

/// A car as one textured triangle list in car space (normals in `extra`) plus the atlas its uvs address: every distinct body texture stacked, then a row holding the wheel texture and a white cell.
/// Tyre sides take the part colour from the white cell; hub caps take the wheel texture, as `ps1_models_lit.wgsl` does.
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
        let hub = car.wheels.get(p.wheel_index).filter(|_| p.wheel).map_or(Mat4::IDENTITY, |m| wheel_matrix(&WheelPose { hub: m.hub, steer: 0.0, spin: 0.0 }));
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

/// A cylinder mesh's radius and height (its axis is y), so a tyre can be rescaled to the spec's.
fn tyre_size(pos: &[f32]) -> (f32, f32) {
    let radial = pos.chunks_exact(3).map(|v| v[0].hypot(v[2])).fold(0.0f32, f32::max).max(1e-6);
    let (lo, hi) = pos.chunks_exact(3).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v[1]), a.1.max(v[1])));
    (radial, (hi - lo).max(1e-6))
}

/// The fake car lighting (colours as authored, sRGB); `Default` is GameConfig's.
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
    /// `car_light_amount`, `sun_direction`, `sun_color`, `sky_color` and `ground_color` of a `GameConfig`.
    pub fn from_config(c: &config::Config) -> Light {
        let triple = |name: &str| {
            let list = c.get(name).and_then(|v| v.as_list()).unwrap_or(&[]);
            [0, 1, 2].map(|i| list.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32)
        };
        Light { dir: triple("sun_direction"), sun: triple("sun_color"), sky: triple("sky_color"), ground: triple("ground_color"), amount: c.f64("car_light_amount") as f32, world: [1.0; 3] }
    }
}

/// How the lamp flares look and what colour they are (`GameConfig.lamp_*`).
#[derive(Clone, Copy, Debug)]
pub struct LampLook {
    pub head_color: [f32; 3],
    pub tail_color: [f32; 3],
    pub size: f32,
    pub core_radius: f32,
    pub halo: f32,
    pub streak: f32,
    pub depth_bias: f32,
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
        }
    }
}

/// The lamps for this frame: where each sits in car space and how brightly it glows (0 is off).
#[derive(Clone, Debug, Default)]
pub struct Lamps {
    pub head: Vec<[f32; 3]>,
    pub tail: Vec<[f32; 3]>,
    pub head_level: f32,
    pub tail_level: f32,
    pub look: LampLook,
}

const MAX_LAMPS: usize = 16;

impl Lamps {
    /// One instance per glowing lamp: (x, y, z, size), (colour, facing along car z), (level, 0, 0, 0).
    fn instances(&self) -> Vec<[[f32; 4]; 3]> {
        let l = &self.look;
        let one = |kind: &[[f32; 3]], color: [f32; 3], facing: f32, level: f32| -> Vec<[[f32; 4]; 3]> {
            if level <= 0.0 {
                return vec![];
            }
            kind.iter().map(|p| [[p[0], p[1], p[2], l.size], [color[0], color[1], color[2], facing], [level, 0.0, 0.0, 0.0]]).collect()
        };
        let mut out = one(&self.head, l.head_color, -1.0, self.head_level);
        out.extend(one(&self.tail, l.tail_color, 1.0, self.tail_level));
        out.truncate(MAX_LAMPS);
        out
    }
}

/// The fake headlight cone as the shaders read it (`HeadlightCone.params`), all in world space.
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
}

impl Cone {
    /// `None` when `amount` is 0 (lights off). `pose` is the car's pose, `car_width` its body width in metres.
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
        })
    }
}

/// The soft shadow quad: `x_axis` and `z_axis` already span the whole quad (footprint plus the blur on each side).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub origin: [f32; 3],
    pub x_axis: [f32; 3],
    pub z_axis: [f32; 3],
    pub footprint: [f32; 2],
    pub soft: f32,
    pub alpha: f32,
}

const SHADOW_LIFT_M: f32 = 0.04;

impl Shadow {
    /// Fits one plane to the ground under the whole shadow quad (centre plus four corners), as `(hit, normal)` for `under`.
    /// The plane is raised until every sampled corner is on or below it, so a crowned or sloped road never pokes through and crops the shadow.
    pub fn ground_plane(pose: &[f32; 12], footprint: [f32; 2], soft: f32, height_at: impl Fn(f32, f32) -> f32) -> ([f32; 3], [f32; 3]) {
        let (cx, cz) = (pose[9], pose[11]);
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or_zero();
        let mut side = flat(Vec3::new(pose[0], pose[1], pose[2]));
        let mut fwd = flat(Vec3::new(pose[6], pose[7], pose[8]));
        if side == Vec3::ZERO || fwd == Vec3::ZERO {
            (side, fwd) = (Vec3::X, Vec3::Z);
        }
        let (hw, hl) = (footprint[0] * 0.5 + soft, footprint[1] * 0.5 + soft);
        let at = |a: f32, b: f32| {
            let p = Vec3::new(cx, 0.0, cz) + side * a + fwd * b;
            Vec3::new(p.x, height_at(p.x, p.z), p.z)
        };
        let centre = at(0.0, 0.0);
        let (l, r, f, b) = (at(-hw, 0.0), at(hw, 0.0), at(0.0, hl), at(0.0, -hl));
        let normal = (f - b).cross(r - l).normalize_or_zero();
        let normal = if normal.y > 0.2 { normal } else { Vec3::Y };
        let raise = [at(-hw, -hl), at(hw, -hl), at(hw, hl), at(-hw, hl), l, r, f, b]
            .iter()
            .map(|p| (*p - centre).dot(normal))
            .fold(0.0, f32::max);
        ((centre + normal * raise).to_array(), normal.to_array())
    }

    /// `CarShadow._physics_process`: lays the quad on the ground hit below the car and fades it with the height; `None` when it is invisible.
    pub fn under(pose: &[f32; 12], hit: [f32; 3], normal: [f32; 3], footprint: [f32; 2], soft: f32, alpha: f32, fade_height: f32) -> Option<Shadow> {
        let up = Vec3::from(normal).normalize();
        let car = Vec3::new(pose[9], pose[10], pose[11]);
        let hit = Vec3::from(hit);
        let fade = 1.0 - car.distance(hit) / fade_height;
        if footprint[0] <= 0.0 || fade <= 0.0 {
            return None;
        }
        let back = Vec3::new(pose[6], pose[7], pose[8]);
        let mut fwd = (-back) - up * (-back).dot(up);
        if fwd.length_squared() < 1e-6 {
            fwd = up.cross(Vec3::X);
        }
        let z = -fwd.normalize();
        let x = up.cross(z).normalize();
        let quad = [footprint[0] + 2.0 * soft, footprint[1] + 2.0 * soft];
        Some(Shadow {
            origin: (hit + up * SHADOW_LIFT_M).to_array(),
            x_axis: (x * quad[0]).to_array(),
            z_axis: (z * quad[1]).to_array(),
            footprint,
            soft,
            alpha: alpha * fade,
        })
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
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PartUniform {
    color: [f32; 4],
    flags: [f32; 4],
    local: [[f32; 4]; 4],
}

/// One wheel as the car draws it this frame: the hub in car space, steering about y and spin about the axle (radians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelPose {
    pub hub: [f32; 3],
    pub steer: f32,
    pub spin: f32,
}

pub fn wheel_matrix(p: &WheelPose) -> Mat4 {
    Mat4::from_translation(Vec3::from(p.hub)) * Mat4::from_rotation_y(p.steer) * Mat4::from_rotation_x(p.spin)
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
struct ConeUniform {
    inv_view_proj: [[f32; 4]; 4],
    apex: [f32; 4],
    dir: [f32; 4],
    right: [f32; 4],
    color: [f32; 4],
    extra: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadowUniform {
    view_proj: [[f32; 4]; 4],
    origin: [f32; 4],
    x_axis: [f32; 4],
    z_axis: [f32; 4],
    shape: [f32; 4],
}

fn pad(c: [f32; 3], w: f32) -> [f32; 4] {
    [c[0], c[1], c[2], w]
}

/// The car's pose in the world as the camera path stores it: three basis columns, then the origin.
pub fn pose_matrix(pose: &[f32; 12]) -> Mat4 {
    let col = |i: usize, w: f32| Vec4::new(pose[i], pose[i + 1], pose[i + 2], w);
    Mat4::from_cols(col(0, 0.0), col(3, 0.0), col(6, 0.0), col(9, 1.0))
}

struct Drawn {
    first_index: u32,
    index_count: u32,
    bind_group: wgpu::BindGroup,
    buffer: wgpu::Buffer,
    color: [f32; 4],
    wheel: Option<usize>,
}

/// The delivery boxes: its own small mesh, drawn only while `Car::cargo_visible`.
struct Cargo {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    bind_group: wgpu::BindGroup,
    _buffer: wgpu::Buffer,
    _texture: wgpu::Texture,
}

pub struct Car {
    pub pose: [f32; 12],
    /// Whether the boxes set by `set_cargo` are drawn; the game switches it on while a delivery's cargo is aboard.
    pub cargo_visible: bool,
    cargo: Option<Cargo>,
    pub light: Light,
    pub shadow: Option<Shadow>,
    pub visible: bool,
    pub wheels: Vec<WheelPose>,
    pub lamps: Lamps,
    /// Car width in metres; the headlight pair is spaced by a fraction of it.
    pub width: f32,
    /// The headlight cone for this frame, set by the game side before `upload`.
    pub cone: Option<Cone>,
    flare_pipeline: wgpu::RenderPipeline,
    flare_buffer: wgpu::Buffer,
    flare_bg: wgpu::BindGroup,
    flare_instances: wgpu::Buffer,
    flare_count: Cell<u32>,
    cone_pipeline: wgpu::RenderPipeline,
    cone_buffer: wgpu::Buffer,
    cone_bgl: wgpu::BindGroupLayout,
    cone_on: Cell<bool>,
    pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    frame: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,
    shadow_buffer: wgpu::Buffer,
    shadow_bg: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: Vec<Drawn>,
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

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Car {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, source: &CarSource) -> Result<Car, String> {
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
            ],
        });
        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("car shadow"), entries: &[uniform_entry(0, vs_fs)] });

        let frame = uniform_buffer(device, "car frame", std::mem::size_of::<FrameUniform>());
        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("car frame"),
            layout: &frame_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() }],
        });
        let shadow_buffer = uniform_buffer(device, "car shadow", std::mem::size_of::<ShadowUniform>());
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("car shadow"),
            layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: shadow_buffer.as_entire_binding() }],
        });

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
        for p in &source.parts {
            let slot = match &p.texture {
                Some(t) => {
                    textures.push(upload_rgba8(device, queue, t)?);
                    textures.len() - 1
                }
                None => 0,
            };
            let view = textures[slot].create_view(&Default::default());
            let buffer = uniform_buffer(device, "car part", std::mem::size_of::<PartUniform>());
            let wheel = p.wheel.then_some(p.wheel_index);
            let local = wheel.and_then(|w| source.wheels.get(w)).map_or(Mat4::IDENTITY, |m| wheel_matrix(&WheelPose { hub: m.hub, steer: 0.0, spin: 0.0 }));
            queue.write_buffer(&buffer, 0, cast_slice(&[PartUniform { color: p.color, flags: [p.wheel as u32 as f32, 0.0, 0.0, 0.0], local: local.to_cols_array_2d() }]));
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("car part"),
                layout: &part_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            });
            let base = vertices.len() as u32;
            parts.push(Drawn { first_index: indices.len() as u32, index_count: p.indices.len() as u32, bind_group, buffer, color: p.color, wheel });
            vertices.extend_from_slice(&p.vertices);
            indices.extend(p.indices.iter().map(|i| base + i));
        }
        let buffer = |label: &str, usage, bytes: &[u8]| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&b, 0, bytes);
            b
        };
        let vertex_buffer = buffer("car vertices", wgpu::BufferUsages::VERTEX, cast_slice(&vertices));
        let index_buffer = buffer("car indices", wgpu::BufferUsages::INDEX, cast_slice(&indices));

        let module = |label: &str, src: &str| device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let lit = module("car", include_str!("../shaders/ps1_models_lit.wgsl"));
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
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: if write { Default::default() } else { wgpu::DepthBiasState { constant: -2, slope_scale: -2.0, clamp: 0.0 } },
            })
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("car"),
            layout: Some(&layout(&[&frame_bgl, &part_bgl])),
            vertex: wgpu::VertexState {
                module: &lit,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth(true),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &lit,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
        let flare_buffer = uniform_buffer(device, "car flare", std::mem::size_of::<FlareUniform>());
        let flare_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("car flare"),
            layout: &flare_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: flare_buffer.as_entire_binding() }],
        });
        let flare_instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("car flares"),
            size: (MAX_LAMPS * std::mem::size_of::<[[f32; 4]; 3]>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let flare_attrs = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
        ];
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent::OVER,
        };
        let flare_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
        let cone_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("car cone"),
            entries: &[
                uniform_entry(0, vs_fs),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
            ],
        });
        let cone_buffer = uniform_buffer(device, "car cone", std::mem::size_of::<ConeUniform>());
        // Multiplies what is drawn by 1 + light: the lit surface's colour already holds its own light, so adding the cone on top is scaling it up.
        let scale_up = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Dst, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent::OVER,
        };
        let cone_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("car cone"),
            layout: Some(&layout(&[&cone_bgl])),
            vertex: wgpu::VertexState { module: &lamp_module, entry_point: Some("cone_vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &lamp_module,
                entry_point: Some("cone_fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: Some(scale_up), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        Ok(Car {
            lamps: Lamps::default(),
            width: 0.0,
            cone: None,
            flare_pipeline,
            flare_buffer,
            flare_bg,
            flare_instances,
            flare_count: Cell::new(0),
            cone_pipeline,
            cone_buffer,
            cone_bgl,
            cone_on: Cell::new(false),
            pose: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            light: Light::default(),
            shadow: None,
            visible: true,
            cargo_visible: false,
            cargo: None,
            pipeline,
            shadow_pipeline,
            frame,
            frame_bg,
            shadow_buffer,
            shadow_bg,
            vertices: vertex_buffer,
            indices: index_buffer,
            parts,
            wheels: source.wheels.iter().map(|m| WheelPose { hub: m.hub, steer: 0.0, spin: 0.0 }).collect(),
            _textures: textures,
        })
    }

    /// Gives the car its cargo boxes (replacing any), hidden until `cargo_visible`.
    pub fn set_cargo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, part: &CarPart) -> Result<(), String> {
        let texture = upload_rgba8(device, queue, &Texture::rgba8("white", 1, 1, vec![255; 4]))?;
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let buffer = uniform_buffer(device, "car cargo", std::mem::size_of::<PartUniform>());
        queue.write_buffer(&buffer, 0, cast_slice(&[PartUniform { color: part.color, flags: [0.0; 4], local: Mat4::IDENTITY.to_cols_array_2d() }]));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("car cargo"),
            layout: &self.pipeline.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let make = |label: &str, usage, bytes: &[u8]| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&b, 0, bytes);
            b
        };
        self.cargo = Some(Cargo {
            vertices: make("car cargo vertices", wgpu::BufferUsages::VERTEX, cast_slice(&part.vertices)),
            indices: make("car cargo indices", wgpu::BufferUsages::INDEX, cast_slice(&part.indices)),
            index_count: part.indices.len() as u32,
            bind_group,
            _buffer: buffer,
            _texture: texture,
        });
        Ok(())
    }

    /// Writes this frame's pose, light and shadow; call before `draw`.
    pub fn upload(&self, queue: &wgpu::Queue, view_proj: &[[f32; 4]; 4], eye: [f32; 3]) {
        let l = &self.light;
        let u = FrameUniform {
            view_proj: *view_proj,
            model: pose_matrix(&self.pose).to_cols_array_2d(),
            light_dir: pad(l.dir, l.amount),
            sun: pad(l.sun, 0.0),
            sky: pad(l.sky, 0.0),
            ground: pad(l.ground, 0.0),
            world_light: pad(l.world, 0.0),
        };
        queue.write_buffer(&self.frame, 0, cast_slice(&[u]));
        for d in self.parts.iter().filter(|d| d.wheel.is_some()) {
            let local = d.wheel.and_then(|w| self.wheels.get(w)).map_or(Mat4::IDENTITY, wheel_matrix);
            queue.write_buffer(&d.buffer, 0, cast_slice(&[PartUniform { color: d.color, flags: [1.0, 0.0, 0.0, 0.0], local: local.to_cols_array_2d() }]));
        }
        if let Some(s) = &self.shadow {
            let u = ShadowUniform {
                view_proj: *view_proj,
                origin: pad(s.origin, 0.0),
                x_axis: pad(s.x_axis, 0.0),
                z_axis: pad(s.z_axis, 0.0),
                shape: [s.footprint[0], s.footprint[1], s.soft, s.alpha],
            };
            queue.write_buffer(&self.shadow_buffer, 0, cast_slice(&[u]));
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
            queue.write_buffer(&self.flare_buffer, 0, cast_slice(&[u]));
            queue.write_buffer(&self.flare_instances, 0, cast_slice(&flares));
        }
        self.cone_on.set(self.cone.is_some());
        if let Some(c) = &self.cone {
            let u = ConeUniform {
                inv_view_proj: Mat4::from_cols_array_2d(view_proj).inverse().to_cols_array_2d(),
                apex: pad(c.apex, c.separation),
                dir: pad(c.dir, c.range),
                right: pad(c.right, c.amount),
                color: pad(c.color, c.cos_inner),
                extra: [c.cos_outer, self.light.world[0], 0.0, 0.0],
            };
            queue.write_buffer(&self.cone_buffer, 0, cast_slice(&[u]));
        }
    }

    fn cargo_drawn(&self) -> Option<&Cargo> {
        self.cargo.as_ref().filter(|_| self.cargo_visible)
    }

    pub fn draw_calls(&self) -> usize {
        self.parts.len() + self.cargo_drawn().is_some() as usize + self.shadow.is_some() as usize + (self.flare_count.get() > 0) as usize + self.cone_on.get() as usize
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if !self.visible {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.frame_bg, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for p in &self.parts {
            pass.set_bind_group(1, &p.bind_group, &[]);
            pass.draw_indexed(p.first_index..p.first_index + p.index_count, 0, 0..1);
        }
        if let Some(c) = self.cargo_drawn() {
            pass.set_bind_group(1, &c.bind_group, &[]);
            pass.set_vertex_buffer(0, c.vertices.slice(..));
            pass.set_index_buffer(c.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..c.index_count, 0, 0..1);
        }
        if self.shadow.is_some() {
            pass.set_pipeline(&self.shadow_pipeline);
            pass.set_bind_group(0, &self.shadow_bg, &[]);
            pass.draw(0..6, 0..1);
        }
        let flares = self.flare_count.get();
        if flares > 0 {
            pass.set_pipeline(&self.flare_pipeline);
            pass.set_bind_group(0, &self.flare_bg, &[]);
            pass.set_vertex_buffer(0, self.flare_instances.slice(..));
            pass.draw(0..6, 0..flares);
        }
    }

    /// Adds the headlight cone to the finished frame in `target`, lighting every pixel `depth` says is within reach; one draw, none when the lights are off.
    pub fn draw_cone(&self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, depth: &wgpu::TextureView) {
        if !self.visible || !self.cone_on.get() {
            return;
        }
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("car cone"),
            layout: &self.cone_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.cone_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("headlight cone"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.cone_pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0];

    #[test]
    fn stock_model_samples_the_atlas_and_keeps_normals() {
        let tex = Texture::rgba8("body", 4, 4, vec![200; 64]);
        let v = |x: f32, u: f32| Vertex { pos: [x, 0.0, 0.0], u, normal: [0.0, 1.0, 0.0], v: 0.5, color: [1.0; 4] };
        let part = CarPart { vertices: vec![v(0.0, 0.0), v(1.0, 1.0), v(2.0, 0.5)], indices: vec![0, 1, 2], texture: Some(tex), color: [0.5, 0.5, 0.5, 1.0], wheel: false, wheel_index: 0 };
        let (atlas, tris) = stock_model(&CarSource { parts: vec![part], wheels: vec![] });
        assert_eq!(tris.len(), 3);
        assert_eq!(atlas.pixels.len() as i64, atlas.width * atlas.height * 4);
        assert!(tris.iter().all(|t| t.uv.iter().all(|c| (0.0..=1.0).contains(c)) && t.extra == [0.0, 1.0, 0.0] && t.color[0] == 0.5));
    }

    #[test]
    fn shadow_lies_flat_under_the_car_and_fades_with_height() {
        let s = Shadow::under(&IDENTITY, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.8, 4.0], 0.3, 0.5, 6.0).unwrap();
        assert!((s.origin[1] - SHADOW_LIFT_M).abs() < 1e-6);
        assert!((s.x_axis[0].abs() - 2.4).abs() < 1e-5 && (s.z_axis[2].abs() - 4.6).abs() < 1e-5);
        assert!((s.alpha - 0.5 * (1.0 - 1.0 / 6.0)).abs() < 1e-6);
        assert!(Shadow::under(&IDENTITY, [0.0, -4.0, 0.0], [0.0, 1.0, 0.0], [1.8, 4.0], 0.3, 0.5, 6.0).is_some());
        assert!(Shadow::under(&IDENTITY, [0.0, -6.0, 0.0], [0.0, 1.0, 0.0], [1.8, 4.0], 0.3, 0.5, 6.0).is_none());
        assert!(Shadow::under(&IDENTITY, [0.0; 3], [0.0, 1.0, 0.0], [0.0, 4.0], 0.3, 0.5, 6.0).is_none());
    }

    #[test]
    fn ground_plane_covers_every_sampled_corner() {
        let slope = |x: f32, _z: f32| 0.3 * x + 0.5 * (x * 3.0).sin().abs();
        let (hit, n) = Shadow::ground_plane(&IDENTITY, [1.8, 4.0], 0.3, slope);
        let n = Vec3::from(n);
        for (x, z) in [(-1.2, -2.3), (1.2, -2.3), (1.2, 2.3), (-1.2, 2.3), (-1.2, 0.0), (1.2, 0.0)] {
            let ground = Vec3::new(x, slope(x, z), z);
            assert!((ground - Vec3::from(hit)).dot(n) <= 1e-4, "ground at {x},{z} pokes above the shadow plane");
        }
        let (hit, n) = Shadow::ground_plane(&IDENTITY, [1.8, 4.0], 0.3, |_, _| 2.0);
        assert!((hit[1] - 2.0).abs() < 1e-5 && n[1] > 0.999);
    }

    #[test]
    fn shadow_follows_the_car_heading_and_the_slope() {
        let yawed = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5, 0.0];
        let s = Shadow::under(&yawed, [0.0; 3], [0.0, 1.0, 0.0], [2.0, 4.0], 0.0, 1.0, 6.0).unwrap();
        assert!(s.z_axis[0].abs() > 3.9 && s.z_axis[2].abs() < 1e-5);
        let tilted = Shadow::under(&IDENTITY, [0.0; 3], [0.0, 0.6, 0.8], [1.0, 1.0], 0.0, 1.0, 6.0).unwrap();
        let (x, z) = (Vec3::from(tilted.x_axis), Vec3::from(tilted.z_axis));
        assert!(x.dot(Vec3::new(0.0, 0.6, 0.8)).abs() < 1e-5 && z.dot(Vec3::new(0.0, 0.6, 0.8)).abs() < 1e-5);
    }

    #[test]
    fn only_glowing_lamps_are_drawn_and_tail_lamps_face_backwards() {
        let mut l = Lamps { head: vec![[-0.5, 0.2, -1.7], [0.5, 0.2, -1.7]], tail: vec![[0.0, 0.2, 1.8]], ..Default::default() };
        assert!(l.instances().is_empty());
        l.tail_level = 0.5;
        let on = l.instances();
        assert_eq!((on.len(), on[0][1][3], on[0][2][0]), (1, 1.0, 0.5));
        l.head_level = 1.0;
        let on = l.instances();
        assert_eq!((on.len(), on[0][1][3], on[2][1][3]), (3, -1.0, 1.0));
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
    fn wheel_matrix_steers_about_y_and_spins_about_the_axle() {
        let m = wheel_matrix(&WheelPose { hub: [1.0, 2.0, 3.0], steer: std::f32::consts::FRAC_PI_2, spin: 0.0 });
        assert!((m.transform_point3(Vec3::new(1.0, 0.0, 0.0)) - Vec3::new(1.0, 2.0, 2.0)).length() < 1e-5);
        let m = wheel_matrix(&WheelPose { hub: [0.0; 3], steer: 0.0, spin: std::f32::consts::FRAC_PI_2 });
        assert!((m.transform_point3(Vec3::X) - Vec3::X).length() < 1e-5);
        assert!((m.transform_point3(Vec3::Y) - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn tyre_size_reads_radius_and_height_of_an_upright_cylinder() {
        let (r, h) = tyre_size(&[0.3, 0.1, 0.0, 0.0, -0.1, 0.3, -0.2, 0.0, 0.0]);
        assert!((r - 0.3).abs() < 1e-6 && (h - 0.2).abs() < 1e-6);
    }
}

//! Headlights shining into the camera: which lamps dazzle it, how strongly and how large. The post-process paints them.

use crate::car::{pose_matrix, LampLook, Lamps};
use crate::cull::Camera;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

pub const MAX_GLARES: usize = 8;
const SIZE_FALLOFF: f32 = 0.43;
const LARGEST: f32 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlareLook {
    pub sizes: [f32; 3],
    pub strengths: [f32; 4],
    pub full_size_m: f32,
    pub range_m: f32,
    pub cos_full: f32,
    pub cos_gone: f32,
}

impl GlareLook {
    pub fn from_config(c: &config::Config) -> GlareLook {
        fn list<const N: usize>(c: &config::Config, name: &str) -> [f32; N] {
            let l = c.get(name).and_then(|v| v.as_list()).unwrap_or(&[]);
            std::array::from_fn(|i| l.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0) as f32)
        }
        let full = c.f64("lamp_glare_full_deg");
        GlareLook {
            sizes: list::<3>(c, "lamp_glare_sizes").map(|s| s.max(1e-4)),
            strengths: list(c, "lamp_glare_strengths"),
            full_size_m: c.f64("lamp_glare_full_size_m").max(0.1) as f32,
            range_m: c.f64("lamp_glare_range_m").max(0.1) as f32,
            cos_full: full.to_radians().cos() as f32,
            cos_gone: c.f64("lamp_glare_gone_deg").max(full + 0.5).to_radians().cos() as f32,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dazzle {
    pub at: [f32; 2],
    pub depth: f32,
    pub strength: f32,
    pub size: f32,
    pub wide: f32,
    pub haze: f32,
}

fn each_of(together: f32, lamps: usize) -> f32 {
    1.0 - (1.0 - together.clamp(0.0, 1.0)).powf(1.0 / lamps as f32)
}

pub fn dazzles(lamps: &Lamps, pose: &[f32; 12], world_light: [f32; 3], camera: &Camera) -> Vec<Dazzle> {
    let look = &lamps.look;
    let g = &look.glare;
    let dark = 1.0 - world_light.iter().sum::<f32>() / 3.0;
    let level = lamps.head_level * dark.clamp(0.0, 1.0);
    if level <= 0.0 {
        return Vec::new();
    }
    let model = pose_matrix(pose);
    let shine = model.transform_vector3(Vec3::NEG_Z).normalize_or_zero();
    let view_proj = Mat4::from_cols_array_2d(&camera.view_proj);
    let zoom = view_proj.row(1).truncate().length();
    let eye = Vec3::from_slice(&camera.pos_radius[..3]);
    let [_, _, wide, haze] = g.strengths;
    let one = |p: &[f32; 4]| {
        let lamp = model.transform_point3(Vec3::new(p[0], p[1], p[2]));
        let distance = lamp.distance(eye);
        let to_eye = (eye - lamp) / distance.max(1e-3);
        let clip = view_proj * (lamp + to_eye * look.depth_bias.min(distance * 0.5)).extend(1.0);
        if clip.w <= 0.0 {
            return None;
        }
        let aim = ((shine.dot(to_eye) - g.cos_gone) / (g.cos_full - g.cos_gone)).clamp(0.0, 1.0);
        let near = 1.0 / (1.0 + (distance / (g.range_m * zoom)).powi(2));
        let strength = level * p[3] * aim * aim * near;
        let at = [clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5];
        let on_screen = at.iter().all(|v| (-0.1..=1.1).contains(v));
        (strength > 0.0 && on_screen).then(|| Dazzle {
            at,
            depth: clip.z / clip.w,
            strength,
            size: (g.full_size_m * zoom / distance.max(1e-3)).powf(SIZE_FALLOFF).min(LARGEST),
            wide: each_of(wide, lamps.head.len()),
            haze: each_of(haze, lamps.head.len()),
        })
    };
    lamps.head.iter().filter_map(one).collect()
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Uniform {
    lamps: [[f32; 4]; MAX_GLARES],
    shapes: [[f32; 4]; MAX_GLARES],
    sizes: [f32; 4],
    tint: [f32; 4],
}

pub(crate) fn uniform(mut dazzles: Vec<Dazzle>, look: &LampLook) -> (Uniform, usize) {
    dazzles.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    dazzles.truncate(MAX_GLARES);
    let mut u = Uniform::zeroed();
    for (i, d) in dazzles.iter().enumerate() {
        u.lamps[i] = [d.at[0], d.at[1], d.depth, d.strength];
        u.shapes[i] = [d.size, d.wide, d.haze, 0.0];
    }
    let (s, [r, g, b]) = (&look.glare, look.head_color);
    u.sizes = [s.sizes[0], s.sizes[1], s.sizes[2], s.strengths[0]];
    u.tint = [r, g, b, s.strengths[1]];
    (u, dazzles.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const POSE: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

    fn car(lamps: usize) -> Lamps {
        let glare = GlareLook { sizes: [0.02, 0.05, 0.2], strengths: [1.0, 0.9, 0.8, 0.3], full_size_m: 10.0, range_m: 50.0, cos_full: 0.99, cos_gone: 0.7 };
        let look = LampLook { glare, ..Default::default() };
        Lamps { head: (0..lamps).map(|i| [i as f32 * 0.1, 0.0, 0.0, 1.0]).collect(), head_level: 1.0, look, ..Default::default() }
    }

    fn seen(lamps: &Lamps, eye: Vec3, look_at: Vec3, world_light: f32) -> Vec<Dazzle> {
        let vp = Mat4::perspective_rh(1.0, 1.5, 4000.0, 0.1) * Mat4::look_at_rh(eye, look_at, Vec3::Y);
        let cam = Camera { planes: [[0.0; 4]; 6], pos_radius: eye.extend(0.0).to_array(), view_proj: vp.to_cols_array_2d(), info: [0; 4] };
        dazzles(lamps, &POSE, [world_light; 3], &cam)
    }

    #[test]
    fn a_headlight_dazzles_most_when_aimed_at_the_camera_and_not_at_all_from_the_side_or_behind() {
        let at = |deg: f32| {
            let eye = Vec3::new(deg.to_radians().sin(), 0.0, -deg.to_radians().cos()) * 10.0;
            seen(&car(1), eye, Vec3::ZERO, 0.0).first().map_or(0.0, |d| d.strength)
        };
        assert!(at(0.0) > at(20.0) && at(20.0) > at(35.0) && at(35.0) > 0.0, "{} {} {}", at(0.0), at(20.0), at(35.0));
        assert_eq!([at(60.0), at(90.0), at(180.0)], [0.0; 3]);
    }

    #[test]
    fn a_headlight_dazzles_less_from_far_away_and_never_by_day_when_broken_or_out_of_view() {
        let from = |m: f32, world_light: f32| seen(&car(1), Vec3::Z * -m, Vec3::ZERO, world_light);
        let (near, far) = (from(10.0, 0.0)[0], from(100.0, 0.0)[0]);
        assert!(near.strength > far.strength && near.size > far.size);
        assert!(near.at.iter().all(|v| (v - 0.5).abs() < 1e-4));
        assert!(from(10.0, 1.0).is_empty());
        assert!(seen(&car(1), Vec3::Z * -10.0, Vec3::Z * -20.0, 0.0).is_empty());
        let mut broken = car(2);
        broken.head[0][3] = 0.0;
        assert_eq!(seen(&broken, Vec3::Z * -10.0, Vec3::ZERO, 0.0).len(), 1);
    }

    #[test]
    fn four_lamps_haze_the_screen_as_much_as_two() {
        let through = |n: usize| seen(&car(n), Vec3::Z * -10.0, Vec3::ZERO, 0.0).iter().map(|d| 1.0 - d.haze).product::<f32>();
        assert!((through(2) - 0.7).abs() < 1e-5 && (through(4) - 0.7).abs() < 1e-5);
    }

    #[test]
    fn the_strongest_lamps_are_kept_when_there_are_too_many() {
        let many = (0..MAX_GLARES + 3).map(|i| Dazzle { strength: i as f32, ..Default::default() }).collect();
        let (u, count) = uniform(many, &LampLook::default());
        assert_eq!((count, u.lamps[0][3], u.lamps[MAX_GLARES - 1][3]), (MAX_GLARES, (MAX_GLARES + 2) as f32, 3.0));
    }
}

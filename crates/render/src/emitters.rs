//! The driving effects' logic with no GPU: when dust, tyre marks, wheel debris, engine smoke and exhaust flames are born and how they age.

use config::{Config, Value};
use gdcompat::streams::make_stream;
use gdcompat::Rng;
use glam::{Mat3, Quat, Vec2, Vec3, Vec4};
use std::collections::VecDeque;

const TICKS_PER_S: f64 = 60.0;
const TAU: f32 = std::f32::consts::TAU;
const ROAD_WEIGHT_MIN: f32 = 0.5;
const TARMAC_SHARE_MIN: f32 = 0.5;
const ICE_WEIGHT_MAX: f32 = 0.5;
const MARK_ROAD_MIN: f32 = 0.05;

fn num(c: &Config, name: &str) -> f64 {
    c.f64(name)
}

fn color(c: &Config, name: &str) -> [f32; 4] {
    let list = c.get(name).and_then(Value::as_list).unwrap_or_else(|| panic!("config field {name} is not a colour"));
    let at = |i: usize| list.get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32;
    [at(0), at(1), at(2), at(3)]
}

fn vec3(c: &Config, name: &str) -> [f32; 3] {
    let list = c.get(name).and_then(Value::as_list).unwrap_or_else(|| panic!("config field {name} is not a vector"));
    let at = |i: usize| list.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    [at(0), at(1), at(2)]
}

#[derive(Clone, Debug)]
pub struct Params {
    pub wheel_width_front: f64,
    pub wheel_width_rear: f64,
    pub wet: bool,

    pub dust_enabled: bool,
    pub dust_max: usize,
    pub dust_size: f64,
    pub dust_growth: f64,
    pub dust_lifetime: f64,
    pub dust_spacing: f64,
    pub dust_min_speed: f64,
    pub dust_inherit: f32,
    pub dust_slip_throw: f32,
    pub dust_rise: f32,
    pub dust_scatter: f32,
    pub dust_drag: f64,
    pub dust_start_opacity: f64,
    pub dust_jitter: f32,
    pub dust_tarmac_min_grip: f64,
    pub dust_color: [f32; 4],
    pub dust_tarmac_color: [f32; 4],
    pub dust_snow_color: [f32; 4],
    pub dust_hide_m: f32,
    pub dust_show_m: f32,

    pub marks_enabled: bool,
    pub mark_color: [f32; 4],
    pub mark_tarmac_color: [f32; 4],
    pub mark_width: f64,
    pub mark_min_speed: f64,
    pub mark_step: f64,
    pub mark_max_segments: usize,
    pub mark_ground_offset: f64,
    pub mark_alpha_enabled: bool,
    pub mark_gravel_full_force: f64,
    pub mark_grip_min: f64,
    pub mark_grip_max: f64,
    pub mark_min_alpha: f64,

    pub debris_enabled: bool,
    pub debris_max: usize,
    pub debris_grass_color: [f32; 4],
    pub debris_grass_width: f64,
    pub debris_grass_length: f64,
    pub debris_jitter: f64,
    pub debris_min_long_grip: f64,
    pub debris_lifetime: f64,
    pub debris_speed_scale: f64,
    pub debris_up_speed: f64,
    pub debris_gravity: f64,
    pub debris_air_resistance: f64,
    pub debris_spawn_count: i64,
    pub debris_spread: f64,

    pub smoke_enabled: bool,
    pub smoke_max: usize,
    pub smoke_per_cut: i64,
    pub smoke_max_per_tick: i64,
    pub smoke_color: [f32; 4],
    pub smoke_size: f32,
    pub smoke_local: [f32; 3],
    pub smoke_growth: f64,
    pub smoke_lifetime: f64,
    pub smoke_rise: f32,
    pub smoke_scatter: f32,

    pub flames_enabled: bool,
    pub flame_frames: usize,
    pub flame_frame_seconds: f64,
    pub flame_texture_px: usize,
    pub flame_pop_seconds: f64,
    pub flame_length: f32,
    pub flame_width: f32,
    pub flame_wobble: f64,
    pub flame_core_fraction: f64,
    pub flame_tint: [f32; 4],
    pub flame_hot: [f32; 4],
    pub flame_cool: [f32; 4],
    pub flame_nitrous_hot: [f32; 4],
    pub flame_nitrous_cool: [f32; 4],
    pub flash_color: [f32; 4],
    pub flash_nitrous: [f32; 4],
    pub flash_strength: f32,
    pub flash_range: f32,
    pub flash_seconds: f64,
}

impl Params {
    pub fn from_config(c: &Config) -> Params {
        let (n, f) = (|k: &str| num(c, k), |k: &str| num(c, k) as f32);
        Params {
            wheel_width_front: n("wheel_width_front"),
            wheel_width_rear: n("wheel_width_rear"),
            wet: false,
            dust_enabled: c.bool("dust_puffs_enabled"),
            dust_max: c.i64("dust_puff_max").max(1) as usize,
            dust_size: n("dust_puff_size_m"),
            dust_growth: n("dust_puff_growth"),
            dust_lifetime: n("dust_puff_lifetime_s"),
            dust_spacing: n("dust_puff_spacing_m").max(0.05),
            dust_min_speed: n("dust_puff_min_speed_mps"),
            dust_inherit: f("dust_puff_inherit"),
            dust_slip_throw: f("dust_puff_slip_throw"),
            dust_rise: f("dust_puff_rise_mps"),
            dust_scatter: f("dust_puff_scatter_mps"),
            dust_drag: n("dust_puff_drag"),
            dust_start_opacity: n("dust_puff_start_opacity").clamp(0.0, 1.0),
            dust_jitter: f("dust_puff_color_jitter"),
            dust_tarmac_min_grip: n("dust_puff_tarmac_min_grip"),
            dust_color: color(c, "dust_puff_color"),
            dust_tarmac_color: color(c, "dust_puff_tarmac_color"),
            dust_snow_color: color(c, "dust_puff_snow_color"),
            dust_hide_m: f("dust_puff_camera_hide_m"),
            dust_show_m: f("dust_puff_camera_show_m"),
            marks_enabled: c.bool("tire_marks_enabled"),
            mark_color: color(c, "tire_mark_color"),
            mark_tarmac_color: color(c, "tire_mark_tarmac_color"),
            mark_width: n("tire_mark_width_m"),
            mark_min_speed: n("tire_mark_min_speed_mps"),
            mark_step: n("tire_mark_segment_step_m"),
            mark_max_segments: c.i64("tire_mark_max_segments").max(2) as usize,
            mark_ground_offset: n("tire_mark_ground_offset_m"),
            mark_alpha_enabled: c.bool("tire_mark_alpha_enabled"),
            mark_gravel_full_force: n("tire_mark_gravel_full_force_n"),
            mark_grip_min: n("tire_mark_tarmac_grip_min"),
            mark_grip_max: n("tire_mark_tarmac_grip_max"),
            mark_min_alpha: n("tire_mark_min_alpha"),
            debris_enabled: c.bool("wheel_particles_enabled"),
            debris_max: c.i64("wheel_particle_max").max(1) as usize,
            debris_grass_color: color(c, "wheel_particle_grass_color"),
            debris_grass_width: n("wheel_particle_grass_width_m"),
            debris_grass_length: n("wheel_particle_grass_length_m"),
            debris_jitter: n("wheel_particle_color_jitter"),
            debris_min_long_grip: n("wheel_particle_min_long_grip"),
            debris_lifetime: n("wheel_particle_lifetime_s"),
            debris_speed_scale: n("wheel_particle_speed_scale"),
            debris_up_speed: n("wheel_particle_up_speed_mps"),
            debris_gravity: n("wheel_particle_gravity_mps2"),
            debris_air_resistance: n("wheel_particle_air_resistance"),
            debris_spawn_count: c.i64("wheel_particle_spawn_count"),
            debris_spread: n("wheel_particle_spread"),
            smoke_enabled: c.bool("engine_smoke_enabled"),
            smoke_max: c.i64("engine_smoke_max").max(1) as usize,
            smoke_per_cut: c.i64("engine_smoke_per_cut"),
            smoke_max_per_tick: c.i64("engine_smoke_max_puffs_per_tick"),
            smoke_color: color(c, "engine_smoke_color"),
            smoke_size: f("engine_smoke_size_m"),
            smoke_local: vec3(c, "engine_smoke_offset"),
            smoke_growth: n("engine_smoke_growth"),
            smoke_lifetime: n("engine_smoke_lifetime_s"),
            smoke_rise: f("engine_smoke_rise_mps"),
            smoke_scatter: f("engine_smoke_scatter_mps"),
            flames_enabled: c.bool("exhaust_flames_enabled"),
            flame_frames: c.i64("exhaust_flame_frames").max(1) as usize,
            flame_frame_seconds: n("exhaust_flame_frame_seconds"),
            flame_texture_px: c.i64("exhaust_flame_texture_px").max(8) as usize,
            flame_pop_seconds: n("exhaust_flame_pop_seconds"),
            flame_length: f("exhaust_flame_length_m"),
            flame_width: f("exhaust_flame_width_m"),
            flame_wobble: n("exhaust_flame_wobble"),
            flame_core_fraction: n("exhaust_flame_core_fraction").clamp(0.0, 1.0),
            flame_tint: color(c, "exhaust_flame_tint"),
            flame_hot: color(c, "exhaust_flame_color_hot"),
            flame_cool: color(c, "exhaust_flame_color_cool"),
            flame_nitrous_hot: color(c, "exhaust_flame_nitrous_color_hot"),
            flame_nitrous_cool: color(c, "exhaust_flame_nitrous_color_cool"),
            flash_color: color(c, "exhaust_flash_color"),
            flash_nitrous: color(c, "exhaust_flash_nitrous_color"),
            flash_strength: f("exhaust_flash_strength"),
            flash_range: f("exhaust_flash_range_m"),
            flash_seconds: n("exhaust_flash_s"),
        }
    }

    pub fn defaults() -> Params {
        Params::from_config(&Config::defaults())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WheelIn {
    pub contact: bool,
    pub radius: f64,
    pub pos: Vec3,
    pub vel: Vec3,
    pub forward: Vec3,
    pub omega: f64,
    pub grip_usage: f64,
    pub long_grip_usage: f64,
    pub force_n: f64,
    pub driven: bool,
    pub front: bool,
    pub road_weight: f32,
    pub tarmac_weight: f32,
    pub ice_weight: f32,
    pub snowy: bool,
}

impl WheelIn {
    fn on_tarmac(&self) -> bool {
        self.tarmac_weight > self.road_weight * TARMAC_SHARE_MIN
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CarIn {
    pub basis: Mat3,
    pub origin: Vec3,
    pub vel: Vec3,
    pub misfires: i64,
    pub limiter_cuts: i64,
    pub nitrous: bool,
}

impl CarIn {
    pub fn at_rest(origin: Vec3) -> CarIn {
        CarIn { basis: Mat3::IDENTITY, origin, vel: Vec3::ZERO, misfires: 0, limiter_cuts: 0, nitrous: false }
    }
}

pub struct Ring<T> {
    pub items: Vec<T>,
    next: usize,
}

impl<T: Copy + Default> Ring<T> {
    pub fn new(max: usize) -> Ring<T> {
        Ring { items: vec![T::default(); max.max(1)], next: 0 }
    }

    pub fn emit(&mut self, t: T) -> usize {
        let i = self.next;
        self.items[i] = t;
        self.next = (self.next + 1) % self.items.len();
        i
    }

    pub fn emits_until_reused(&self, slot: usize) -> usize {
        (slot + self.items.len() - self.next) % self.items.len()
    }
}

fn cuts_since(last: i64, now: i64) -> i64 {
    if now < last {
        now
    } else {
        now - last
    }
}

fn age_life(life: &mut f32, dt: f64) -> bool {
    *life = (*life as f64 - dt) as f32;
    *life > 0.0
}

fn life_used(life: f32, max_life: f32) -> f64 {
    1.0 - life as f64 / (max_life as f64).max(1e-6)
}

#[derive(Clone, Copy, Default)]
pub struct Puff {
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub max_life: f32,
    pub shape: Mat3,
    pub color: Vec3,
}

pub fn puff_size(p: &Params, t: f64) -> f32 {
    let e = 1.0 - (1.0 - t) * (1.0 - t);
    (p.dust_size * gdcompat::lerpf(1.0, p.dust_growth, e.clamp(0.0, 1.0))) as f32
}

impl Puff {
    pub fn age(&self) -> f64 {
        life_used(self.life, self.max_life)
    }
}

fn ground_contact(w: &WheelIn) -> Vec3 {
    Vec3::new(w.pos.x, (w.pos.y as f64 - w.radius) as f32, w.pos.z)
}

fn contact_earlier(w: &WheelIn, seconds_ago: f64) -> Vec3 {
    ground_contact(w) - w.vel * seconds_ago as f32
}

fn scrub_velocity(w: &WheelIn) -> Vec3 {
    w.vel - w.forward * (w.omega * w.radius) as f32
}

pub struct Dust {
    pub pool: Ring<Puff>,
    travel: Vec<f32>,
    rng: Rng,
}

impl Dust {
    pub fn new(p: &Params, seed: i64) -> Dust {
        Dust { pool: Ring::new(p.dust_max), travel: Vec::new(), rng: make_stream(seed, "dust_puffs", 0) }
    }

    pub fn live(&self) -> usize {
        self.pool.items.iter().filter(|p| p.life > 0.0).count()
    }

    pub fn dissolve(&self, slot: usize, p: &Params) -> f32 {
        let older_half = self.pool.items.len() as f32 * 0.5;
        let near_reuse = 1.0 - self.pool.emits_until_reused(slot) as f32 / older_half;
        let age = self.pool.items[slot].age();
        let fade = 1.0 - p.dust_start_opacity * (1.0 - age);
        near_reuse.max(fade as f32)
    }

    pub fn tick(&mut self, p: &Params, dt: f64, wheels: &[WheelIn]) -> Vec<usize> {
        if !p.dust_enabled {
            return Vec::new();
        }
        self.advance(p, dt);
        self.emit(p, dt, wheels)
    }

    fn advance(&mut self, p: &Params, dt: f64) {
        let drag = (1.0 - p.dust_drag * dt).max(0.0) as f32;
        for puff in self.pool.items.iter_mut().filter(|q| q.life > 0.0) {
            if !age_life(&mut puff.life, dt) {
                continue;
            }
            puff.vel *= drag;
            puff.pos += puff.vel * dt as f32;
        }
    }

    fn emit(&mut self, p: &Params, dt: f64, wheels: &[WheelIn]) -> Vec<usize> {
        if self.travel.len() != wheels.len() {
            self.travel = vec![0.0; wheels.len()];
        }
        let mut born = Vec::new();
        for (k, w) in wheels.iter().enumerate().filter(|(_, w)| w.contact) {
            let scrub = scrub_velocity(w);
            let sliding = w.grip_usage >= p.dust_tarmac_min_grip;
            let mut rate = Vec2::new(w.vel.x, w.vel.z).length() as f64;
            if rate < p.dust_min_speed {
                rate = 0.0;
            }
            if sliding {
                rate = rate.max(scrub.length() as f64);
            }
            let mut tint = None;
            if rate > 0.0 && !p.wet && w.ice_weight < ICE_WEIGHT_MAX {
                tint = self.colour_for(p, w);
                if w.on_tarmac() && !sliding {
                    tint = None;
                }
            }
            let Some(tint) = tint else {
                self.travel[k] = 0.0;
                continue;
            };
            self.travel[k] = (self.travel[k] as f64 + rate * dt) as f32;
            while self.travel[k] as f64 >= p.dust_spacing {
                self.travel[k] = (self.travel[k] as f64 - p.dust_spacing) as f32;
                let cp = contact_earlier(w, self.travel[k] as f64 / rate);
                born.push(self.puff(p, cp, w.vel * p.dust_inherit + scrub * p.dust_slip_throw, tint));
            }
        }
        born
    }

    fn colour_for(&self, p: &Params, w: &WheelIn) -> Option<[f32; 4]> {
        if w.road_weight < ROAD_WEIGHT_MIN {
            return None;
        }
        if w.snowy && w.road_weight < 1.0 {
            return Some(p.dust_snow_color);
        }
        Some(if w.on_tarmac() { p.dust_tarmac_color } else { p.dust_color })
    }

    fn puff(&mut self, p: &Params, cp: Vec3, base_vel: Vec3, c: [f32; 4]) -> usize {
        let r = &mut self.rng;
        let s = p.dust_scatter;
        let vel = base_vel + Vec3::new(r.randf_range(-s, s), p.dust_rise + r.randf_range(0.0, s), r.randf_range(-s, s));
        let pos = cp + Vec3::new(r.randf_range(-0.25, 0.25), p.dust_size as f32, r.randf_range(-0.25, 0.25));
        let life = (p.dust_lifetime * r.randf_range(0.8, 1.2) as f64) as f32;
        let stretch = Vec3::new(r.randf_range(0.75, 1.25), r.randf_range(0.7, 1.0), r.randf_range(0.75, 1.25)) * r.randf_range(0.7, 1.3);
        let q = Quat::from_xyzw(r.randf_range(-1.0, 1.0), r.randf_range(-1.0, 1.0), r.randf_range(-1.0, 1.0), r.randf_range(-1.0, 1.0));
        let q = if q.length_squared() > 1e-12 { q.normalize() } else { Quat::IDENTITY };
        let f = 1.0 + r.randf_range(-p.dust_jitter, p.dust_jitter);
        let color = Vec3::new(c[0] * f, c[1] * f, c[2] * f);
        self.pool.emit(Puff { pos, vel, life, max_life: life, shape: Mat3::from_quat(q) * Mat3::from_diagonal(stretch), color })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub left: Vec3,
    pub right: Vec3,
    pub connected: bool,
    pub alpha: f32,
}

#[derive(Default)]
pub struct Ribbon {
    pub points: VecDeque<Point>,
    last: Option<Vec2>,
}

impl Ribbon {
    pub fn cut(&mut self) {
        self.last = None;
    }

    pub fn quads(&self) -> usize {
        self.points.iter().skip(1).filter(|p| p.connected).count()
    }

    pub fn lay(&mut self, p: &Params, wheel: &WheelIn, car: &CarIn, width: f32, alpha: f32) {
        let wxz = Vec2::new(wheel.pos.x, wheel.pos.z);
        if let Some(l) = self.last {
            if (wxz.distance(l) as f64) < p.mark_step {
                return;
            }
        }
        let across = self.across(wxz, car);
        let y = (wheel.pos.y as f64 - wheel.radius + p.mark_ground_offset) as f32;
        let (centre, half) = (Vec3::new(wheel.pos.x, y, wheel.pos.z), Vec3::new(across.x, 0.0, across.y) * (width * 0.5));
        let point = Point { left: centre + half, right: centre - half, connected: self.last.is_some(), alpha };
        self.points.push_back(point);
        while self.points.len() > p.mark_max_segments {
            self.points.pop_front();
        }
        self.last = Some(wxz);
    }

    fn across(&self, wxz: Vec2, car: &CarIn) -> Vec2 {
        let perp = |d: Vec2| {
            let n = d.normalize();
            Vec2::new(-n.y, n.x)
        };
        if let Some(l) = self.last {
            let travel = wxz - l;
            if travel.length() > 0.0001 {
                return perp(travel);
            }
        }
        let v = Vec2::new(car.vel.x, car.vel.z);
        if v.length() > 0.0001 {
            return perp(v);
        }
        let right = Vec2::new(car.basis.x_axis.x, car.basis.x_axis.z);
        if right.length() < 0.001 {
            Vec2::new(0.0, 1.0)
        } else {
            right.normalize()
        }
    }
}

#[derive(Default)]
pub struct Marks {
    pub ribbons: Vec<Ribbon>,
}

impl Marks {
    pub fn cut(&mut self) {
        self.ribbons.iter_mut().for_each(Ribbon::cut);
    }

    pub fn tick(&mut self, p: &Params, car: &CarIn, wheels: &[WheelIn]) {
        self.ribbons.resize_with(wheels.len(), Ribbon::default);
        if !p.marks_enabled {
            self.cut();
            return;
        }
        if (car.vel.length() as f64) < p.mark_min_speed {
            self.cut();
            return;
        }
        for (k, w) in wheels.iter().enumerate() {
            if !w.contact {
                self.ribbons[k].cut();
                continue;
            }
            let mut colour = p.mark_color;
            let mut strength = if p.mark_gravel_full_force <= 0.0 { 1.0 } else { (w.force_n / p.mark_gravel_full_force).clamp(0.0, 1.0) };
            if w.road_weight <= MARK_ROAD_MIN {
                self.ribbons[k].cut();
                continue;
            }
            if w.on_tarmac() {
                colour = p.mark_tarmac_color;
                let usage = w.grip_usage;
                strength = if p.mark_grip_max <= p.mark_grip_min {
                    if usage >= p.mark_grip_max { 1.0 } else { 0.0 }
                } else {
                    ((usage - p.mark_grip_min) / (p.mark_grip_max - p.mark_grip_min)).clamp(0.0, 1.0)
                };
            }
            if strength <= p.mark_min_alpha {
                self.ribbons[k].cut();
                continue;
            }
            let alpha = if p.mark_alpha_enabled { (colour[3] as f64 * strength) as f32 } else { colour[3] };
            let tyre = if w.front { p.wheel_width_front } else { p.wheel_width_rear };
            let width = if tyre <= 0.0 { p.mark_width } else { tyre };
            self.ribbons[k].lay(p, w, car, width as f32, alpha);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Debris {
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub roll: f32,
    pub half: [f32; 2],
    pub color: [f32; 4],
}

pub struct WheelDebris {
    pub pool: Ring<Debris>,
    rng: Rng,
}

impl WheelDebris {
    pub fn new(p: &Params, seed: i64) -> WheelDebris {
        WheelDebris { pool: Ring::new(p.debris_max), rng: make_stream(seed, "wheel_particles", 0) }
    }

    pub fn live(&self) -> usize {
        self.pool.items.iter().filter(|d| d.life > 0.0).count()
    }

    pub fn tick(&mut self, p: &Params, dt: f64, wheels: &[WheelIn]) -> Vec<usize> {
        if !p.debris_enabled {
            return Vec::new();
        }
        self.advance(p, dt);
        let mut born = Vec::new();
        for w in wheels.iter().filter(|w| w.driven && w.contact) {
            if w.long_grip_usage < p.debris_min_long_grip || w.road_weight >= ROAD_WEIGHT_MIN {
                continue;
            }
            self.spray(p, dt, w, &mut born);
        }
        born
    }

    fn advance(&mut self, p: &Params, dt: f64) {
        let drag = (1.0 - p.debris_air_resistance * dt).max(0.0) as f32;
        for d in self.pool.items.iter_mut().filter(|d| d.life > 0.0) {
            if !age_life(&mut d.life, dt) {
                continue;
            }
            d.vel.y = (d.vel.y as f64 - p.debris_gravity * dt) as f32;
            d.vel *= drag;
            d.pos += d.vel * dt as f32;
        }
    }

    fn spray(&mut self, p: &Params, dt: f64, w: &WheelIn, born: &mut Vec<usize>) {
        let surface_speed = (w.omega * w.radius) as f32;
        let scrub = scrub_velocity(w);
        let dir = if scrub.length() > 0.01 { scrub.normalize() } else { -w.forward };
        let throw = (surface_speed.abs() as f64 * p.debris_speed_scale) as f32;
        let base = dir * throw + Vec3::Y * p.debris_up_speed as f32;
        let spread = (p.debris_spread * throw as f64) as f32;
        let half = [(p.debris_grass_width * 0.5) as f32, (p.debris_grass_length * 0.5) as f32];
        let blades = (p.debris_spawn_count.max(1) as f64 * dt * TICKS_PER_S).round() as i64;
        for later in (0..blades).rev() {
            let cp = contact_earlier(w, dt * later as f64 / blades as f64);
            let r = &mut self.rng;
            let jitter = Vec3::new(r.randf_range(-1.0, 1.0), r.randf_range(0.0, 1.0), r.randf_range(-1.0, 1.0)) * spread;
            let pos = cp + Vec3::new(r.randf_range(-0.1, 0.1), r.randf_range(0.0, 0.05), r.randf_range(-0.1, 0.1));
            let roll = r.randf_range(0.0, TAU);
            let f = if p.debris_jitter > 0.0 { 1.0 + r.randf_range(-p.debris_jitter as f32, p.debris_jitter as f32) } else { 1.0 };
            let g = p.debris_grass_color;
            let color = [g[0] * f, g[1] * f, g[2] * f, g[3]];
            born.push(self.pool.emit(Debris { pos, vel: base + jitter, life: p.debris_lifetime as f32, roll, half, color }));
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Smoke {
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub max_life: f32,
}

impl Smoke {
    pub fn fraction(&self) -> f64 {
        life_used(self.life, self.max_life)
    }

    pub fn scale(&self, p: &Params) -> f32 {
        gdcompat::lerpf(1.0, p.smoke_growth, self.fraction()) as f32
    }

    pub fn alpha(&self, p: &Params) -> f32 {
        (p.smoke_color[3] as f64 * (1.0 - self.fraction())) as f32
    }
}

pub struct EngineSmoke {
    pub pool: Ring<Smoke>,
    last_misfires: i64,
    rng: Rng,
}

impl EngineSmoke {
    pub fn new(p: &Params, seed: i64, misfires: i64) -> EngineSmoke {
        EngineSmoke { pool: Ring::new(p.smoke_max), last_misfires: misfires, rng: make_stream(seed, "engine_smoke", 0) }
    }

    pub fn live(&self) -> usize {
        self.pool.items.iter().filter(|s| s.life > 0.0).count()
    }

    pub fn tick(&mut self, p: &Params, dt: f64, car: &CarIn, local: Vec3) -> Vec<usize> {
        if !p.smoke_enabled {
            return Vec::new();
        }
        for s in self.pool.items.iter_mut().filter(|s| s.life > 0.0) {
            if age_life(&mut s.life, dt) {
                s.pos += s.vel * dt as f32;
            }
        }
        let new_cuts = cuts_since(self.last_misfires, car.misfires);
        self.last_misfires = car.misfires;
        let mut born = Vec::new();
        if new_cuts <= 0 {
            return born;
        }
        let origin = car.basis * local + car.origin;
        for _ in 0..new_cuts.min(p.smoke_max_per_tick) {
            for _ in 0..p.smoke_per_cut.max(1) {
                let r = &mut self.rng;
                let scatter = Vec3::new(r.randf_range(-1.0, 1.0), r.randf_range(0.0, 0.5), r.randf_range(-1.0, 1.0)) * p.smoke_scatter;
                let vel = Vec3::Y * p.smoke_rise + scatter;
                let pos = origin + Vec3::new(r.randf_range(-0.1, 0.1), r.randf_range(-0.05, 0.05), r.randf_range(-0.1, 0.1));
                let life = p.smoke_lifetime as f32;
                born.push(self.pool.emit(Smoke { pos, vel, life, max_life: life }));
            }
        }
        born
    }
}

pub fn flame_frame(p: &Params, index: usize, nitrous: bool) -> Vec<[u8; 4]> {
    let size = p.flame_texture_px;
    let mut rng = make_stream_raw(&format!("exhaust_flame_{index}"));
    let reach = rng.randf_range(0.82, 1.0) as f64;
    let phase = rng.randf_range(0.0, TAU) as f64;
    let freq = rng.randf_range(1.6, 3.2) as f64;
    let (hot, cool) = if nitrous { (p.flame_nitrous_hot, p.flame_nitrous_cool) } else { (p.flame_hot, p.flame_cool) };
    let (hot, cool) = (hot.map(f64::from), cool.map(f64::from));
    let core = p.flame_core_fraction;
    let mut px = vec![[0u8; 4]; size * size];
    let last = (size - 1) as f64;
    for y in 0..size {
        let along = 1.0 - y as f64 / last;
        if along > reach {
            continue;
        }
        let t = along / reach.max(1e-5);
        let half_w = (0.30 + 0.70 * (t.powf(0.6) * std::f64::consts::PI).sin()) * (1.0 - t.powf(2.2)) * 0.5;
        if half_w <= 0.0 {
            continue;
        }
        let centre = 0.5 + (t * std::f64::consts::PI * freq + phase).sin() * p.flame_wobble * t;
        for x in 0..size {
            let dx = x as f64 / last - centre;
            let edge = dx.abs() / half_w;
            if edge >= 1.0 {
                continue;
            }
            let alpha = (1.0 - edge).powf(1.6) * (1.0 - t).powf(0.55);
            let mut c: [f64; 4] = std::array::from_fn(|i| hot[i] + (cool[i] - hot[i]) * t);
            if edge < core && t < 0.55 {
                let k = (1.0 - edge / core.max(1e-5)) * (1.0 - t / 0.55);
                c = std::array::from_fn(|i| c[i] + (1.0 - c[i]) * k);
            }
            let byte = |v: f64| (v * 255.0).clamp(0.0, 255.0) as u8;
            px[y * size + x] = [byte(c[0]), byte(c[1]), byte(c[2]), byte(alpha * c[3])];
        }
    }
    px
}

fn make_stream_raw(name: &str) -> Rng {
    Rng::new(gdcompat::fnv1a32(name) as u64)
}

pub fn gear_rpm(speed_ms: f64, ratios: &[f64], final_drive: f64, wheel_radius: f64, redline_rpm: f64) -> (usize, f64) {
    if ratios.is_empty() {
        return (0, 0.0);
    }
    let wheel_rpm = speed_ms.max(0.0) / wheel_radius.max(1e-4) / TAU as f64 * 60.0;
    for (i, ratio) in ratios.iter().enumerate() {
        let rpm = wheel_rpm * ratio * final_drive;
        if rpm <= redline_rpm || i + 1 == ratios.len() {
            return (i, rpm);
        }
    }
    (ratios.len() - 1, 0.0)
}

pub struct Flames {
    pub pipes: Vec<Vec4>,
    pub lit: bool,
    pub burn: f64,
    pub nitrous: bool,
    pub flash: f64,
    pub frame: usize,
    frame_timer: f64,
    last_cuts: i64,
    rng: Rng,
}

impl Flames {
    pub fn new(seed: i64, pipes: Vec<Vec4>, cuts: i64) -> Flames {
        Flames { pipes, lit: false, burn: 0.0, nitrous: false, flash: 0.0, frame: 0, frame_timer: 0.0, last_cuts: cuts, rng: make_stream(seed, "exhaust_flames", 0) }
    }

    pub fn tick(&mut self, p: &Params, dt: f64, car: &CarIn) {
        if !p.flames_enabled {
            (self.lit, self.flash) = (false, 0.0);
            return;
        }
        let fresh = cuts_since(self.last_cuts, car.limiter_cuts) > 0;
        self.last_cuts = car.limiter_cuts;
        if fresh {
            self.burn = p.flame_pop_seconds;
        } else if self.burn > 0.0 {
            self.burn = (self.burn - dt).max(0.0);
        }
        let lit = self.burn > 0.0 || car.nitrous;
        self.lit = lit;
        if lit {
            self.nitrous = car.nitrous;
        }
        self.flash = if fresh || car.nitrous { 1.0 } else { (self.flash - dt / p.flash_seconds.max(1e-4)).max(0.0) };
        if lit && p.flame_frames >= 2 {
            self.frame_timer += dt;
            if self.frame_timer >= p.flame_frame_seconds.max(1e-4) {
                self.frame_timer = 0.0;
                let step = self.rng.randi_range(1, p.flame_frames as i32 - 1) as usize;
                self.frame = (self.frame + step) % p.flame_frames;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gear_and_rpm_follow_speed_from_first_to_top() {
        let ratios = [3.0, 2.0, 1.0];
        let speed_at = |rpm: f64, ratio: f64| rpm / (ratio * 2.0) / 60.0 * TAU as f64 * 0.4;
        let rd = 4000.0;
        let (g, rpm) = gear_rpm(0.0, &ratios, 2.0, 0.4, rd);
        assert_eq!(g, 0);
        assert!(rpm.abs() < 1e-9);
        let (g, rpm) = gear_rpm(speed_at(3000.0, 3.0), &ratios, 2.0, 0.4, rd);
        assert_eq!(g, 0);
        assert!((rpm - 3000.0).abs() < 1e-6);
        let (g, rpm) = gear_rpm(speed_at(3000.0, 2.0), &ratios, 2.0, 0.4, rd);
        assert_eq!(g, 1);
        assert!((rpm - 3000.0).abs() < 1e-6);
        let (g, rpm) = gear_rpm(speed_at(rd + 1000.0, 1.0), &ratios, 2.0, 0.4, rd);
        assert_eq!(g, 2);
        assert!(rpm > rd, "top gear over the redline stays in top gear and shows the limiter");
        assert_eq!(gear_rpm(20.0, &[], 2.0, 0.4, rd), (0, 0.0));
    }

    #[test]
    fn the_flash_fades_after_a_backfire_and_holds_while_nitrous_flows() {
        let mut p = Params::defaults();
        (p.flames_enabled, p.flash_seconds, p.flame_pop_seconds) = (true, 0.1, 0.02);
        let mut flames = Flames::new(1, Vec::new(), 0);
        let mut car = CarIn::at_rest(Vec3::ZERO);
        flames.tick(&p, 0.05, &car);
        assert_eq!(flames.flash, 0.0);
        car.limiter_cuts = 1;
        flames.tick(&p, 0.05, &car);
        assert_eq!(flames.flash, 1.0);
        flames.tick(&p, 0.05, &car);
        assert!((flames.flash - 0.5).abs() < 1e-9);
        flames.tick(&p, 0.06, &car);
        assert_eq!(flames.flash, 0.0);
        car.nitrous = true;
        for _ in 0..5 {
            flames.tick(&p, 0.05, &car);
            assert_eq!(flames.flash, 1.0);
        }
        car.nitrous = false;
        flames.tick(&p, 0.05, &car);
        assert!(flames.nitrous && flames.flash > 0.0, "nitrous light fades out in its own colour");
        p.flames_enabled = false;
        flames.tick(&p, 0.01, &car);
        assert_eq!(flames.flash, 0.0);
    }

    #[test]
    fn a_cut_counter_that_restarts_still_emits_its_new_cuts() {
        let mut p = Params::defaults();
        p.smoke_enabled = true;
        p.smoke_max_per_tick = 4;
        p.smoke_per_cut = 1;
        let mut smoke = EngineSmoke::new(&p, 1, 40);
        let mut car = CarIn::at_rest(Vec3::ZERO);
        car.misfires = 2;
        assert!(!smoke.tick(&p, 1.0 / 60.0, &car, Vec3::ZERO).is_empty());
    }

    #[test]
    fn a_limiter_counter_that_restarts_still_lights_the_flame() {
        let mut p = Params::defaults();
        p.flames_enabled = true;
        p.flame_pop_seconds = 0.5;
        let mut flames = Flames::new(1, Vec::new(), 40);
        let mut car = CarIn::at_rest(Vec3::ZERO);
        car.limiter_cuts = 2;
        flames.tick(&p, 1.0 / 60.0, &car);
        assert!(flames.lit);
    }

    #[test]
    fn a_clean_wheel_on_the_grassy_edge_of_a_tarmac_road_leaves_no_gravel_rut() {
        let mut p = Params::defaults();
        p.marks_enabled = true;
        let marked = |road_weight: f32, tarmac_weight: f32| {
            let mut marks = Marks::default();
            for i in 0..10 {
                let vel = Vec3::new(0.0, 0.0, 20.0);
                let pos = Vec3::new(0.0, 0.35, i as f32);
                let wheel = WheelIn { contact: true, radius: 0.35, pos, vel, forward: Vec3::Z, omega: 0.0, grip_usage: 0.0, long_grip_usage: 0.0, force_n: 1e6, driven: true, front: false, road_weight, tarmac_weight, ice_weight: 0.0, snowy: false };
                marks.tick(&p, &CarIn { vel, ..CarIn::at_rest(pos) }, &[wheel]);
            }
            marks.ribbons[0].points.len() > 1
        };
        assert!(marked(1.0, 0.0) && marked(0.4, 0.0), "gravel takes a rut, at its edge too");
        assert!(!marked(1.0, 1.0) && !marked(0.4, 0.4), "tarmac takes none, at its edge either");
    }

    fn driving_wheel(z: f32, speed: f32) -> WheelIn {
        WheelIn { contact: true, radius: 0.35, pos: Vec3::new(0.0, 0.35, z), vel: Vec3::Z * speed, forward: Vec3::Z, omega: speed as f64 / 0.35, grip_usage: 0.0, long_grip_usage: 0.0, force_n: 0.0, driven: true, front: false, road_weight: 1.0, tarmac_weight: 0.0, ice_weight: 0.0, snowy: false }
    }

    #[test]
    fn a_dust_trail_has_no_clumps_or_gaps_at_a_low_frame_rate() {
        let mut p = Params::defaults();
        (p.dust_enabled, p.dust_max, p.dust_spacing, p.dust_min_speed, p.dust_scatter, p.dust_inherit) = (true, 256, 0.25, 1.0, 0.0, 0.0);
        let (speed, dt) = (30.0, 4.0 / 60.0);
        let mut dust = Dust::new(&p, 0);
        let mut trail = Vec::new();
        for frame in 1..=10 {
            let wheel = driving_wheel(frame as f32 * speed * dt as f32, speed);
            for slot in dust.tick(&p, dt, &[wheel]) {
                trail.push(dust.pool.items[slot].pos.z);
            }
        }
        assert_eq!(trail.len(), 80);
        for (i, z) in trail.iter().enumerate() {
            let due = (i + 1) as f32 * 0.25;
            assert!((z - due).abs() < 0.26, "puff {i} is at {z}, not where the wheel was at {due}");
        }
    }

    #[test]
    fn a_wheel_spinning_on_grass_throws_as_many_blades_a_second_at_any_frame_rate() {
        let mut p = Params::defaults();
        (p.debris_enabled, p.debris_max, p.debris_spawn_count, p.debris_min_long_grip) = (true, 1000, 3, 1.0);
        let thrown = |ticks_per_frame: usize| {
            let mut debris = WheelDebris::new(&p, 0);
            let wheel = WheelIn { road_weight: 0.0, long_grip_usage: 2.0, ..driving_wheel(0.0, 0.0) };
            (0..24 / ticks_per_frame).map(|_| debris.tick(&p, ticks_per_frame as f64 / 60.0, &[wheel]).len()).sum::<usize>()
        };
        assert_eq!([thrown(1), thrown(2), thrown(8)], [72; 3]);
    }
}

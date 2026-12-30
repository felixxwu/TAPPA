//! Ties a `Run` to the game: starting it against an opponent, building each stage on the roads, the per-tick clock, pay, the upgrades and the screens.

use crate::TickInput;
use super::speed_traps::Course;
use super::stage::{self, Graph};
use super::{Params, Phase, Run, WrongWay};
use self::stage_end::StageEnd;
use crate::audio::sounds::countdown_sound;
use crate::fitting;
use crate::hud::trap::TrapPanel;
use crate::pages::common::{Entry, Row};
use crate::pages::confirm::{Action, ConfirmSpec};
use crate::pages::run::RunPage;
use crate::world_systems::roads::RoadMap;
use crate::world_systems::Attempt;
use crate::Game;
use config::Value as Cv;
use serde_json::{json, Value};
use std::sync::Arc;
use ui::number::money;
use ui::theme::Role;

const WRONG_WAY_ROAD_MIN: f32 = 0.5;
pub const LEVEL_STALE_NOTICE: &str = "Level data is out of date. Roads and ground may be wrong.";

pub mod lobby_flow;
pub mod mp_menu;
pub mod roam;
mod run_pages;
mod upgrades;
pub mod saved;
pub mod spectate;
pub(crate) mod stage_end;

const LIMPING_HP: f64 = 1.0;
const DT: f64 = 1.0 / 60.0;
pub(crate) const STATS_KEY: &str = "run_stats";
const START_TRIES: usize = 400;
pub const RESTART_STAGE: &str = "Restart stage";
const HEADING_LOOKAHEAD: usize = 4;

const ENGINE_KEY: &str = "engine:";
pub const FIT_PARTS: &str = "fit";
const CROWD_SPREAD: f64 = 0.7;
const COIN_LIFT_M: f32 = 1.0;
const ROLL_FROM: f64 = 0.25;
const ROLL_BRAKING: f64 = 3.0;
const ROLL_TOP_MPS: f64 = 6.0;
const ROLL_GAS_GAIN: f64 = 0.5;
const ROLL_GAS_MOST: f64 = 0.7;
const ROLL_BRAKE_GAIN: f64 = 0.6;
const ROLL_STILL_MPS: f64 = 1.1;
const LINE_UP_SHORT_M: f64 = 0.2;
const SEED_MIX: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Main,
    Opponents,
    Cars,
    Garage,
    Parts,
    Engines,
    Stats,
    Resume,
    Intro,
    Roadmap,
    Ready,
    Stage,
    Finish,
    Replay,
    Cleared,
    Leaderboard,
    Upgrades,
    Failed,
    Over,
    Victory,
    Roam,
    RoamCars,
    RoamParts,
    Multiplayer,
    JoinCode,
    Invite,
    WaitStart,
    Waiting,
}

impl Screen {
    pub(crate) fn has_gear(self) -> bool {
        matches!(self, Screen::Intro | Screen::Roadmap | Screen::Ready | Screen::Finish | Screen::Replay | Screen::Cleared | Screen::Leaderboard | Screen::Upgrades | Screen::Failed | Screen::Over | Screen::Victory)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Popup {
    BuyPart(String),
    BuyCard(String),
}

pub use super::stats::Stats;

pub const GROUP_KEY: &str = "group:";

pub fn group_entry(g: &fitting::Group) -> Entry {
    Entry::new(&format!("{GROUP_KEY}{}", g.name), &g.name).icon(&g.icon).opens()
}

pub fn time_text(s: f64) -> String {
    let tenths = (s.max(0.0) * 10.0).round() as i64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

pub fn penalty_text(penalty_s: f64) -> String {
    format!("Time penalty: +{penalty_s:.2}s")
}

pub fn tape_points(g: &Game) -> Vec<[[f32; 3]; 2]> {
    let at = |p: [f32; 2]| [p[0], g.ground_height(p[0] as f64, p[1] as f64) as f32, p[1]];
    g.systems.run_tapes.iter().map(|t| [at(t.a), at(t.b)]).collect()
}

pub const RACING_LINE_KEY: &str = "racing_line";
const LINE_AHEAD_M: f32 = 150.0;
const LINE_BEHIND_M: f32 = 12.0;
const LINE_LIFT_M: f32 = 0.08;
const CHEVRON_GAP_M: f32 = 3.0;
const CHEVRON_SPAN_M: f32 = 0.7;
const BRAKE_BLEND_MPS: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chevron {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub brake: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RacingLine {
    Off,
    Braking,
    Line,
    Full,
}

pub const RACING_LINES: [(RacingLine, &str); 4] = [
    (RacingLine::Off, "Off"),
    (RacingLine::Braking, "Braking only"),
    (RacingLine::Line, "Line only"),
    (RacingLine::Full, "Full"),
];

pub fn racing_line(g: &Game) -> RacingLine {
    match g.profile.get_setting(RACING_LINE_KEY) {
        Some(Value::Bool(false)) => RacingLine::Off,
        saved => saved.and_then(Value::as_i64).and_then(|v| RACING_LINES.iter().find(|l| l.0 as i64 == v)).map_or(RacingLine::Full, |l| l.0),
    }
}

pub fn racing_line_chevrons(g: &Game) -> Vec<Chevron> {
    let shown = racing_line(g);
    let Some(r) = g.systems.run().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving) && shown != RacingLine::Off) else { return Vec::new() };
    let v = g.car.vehicle.linear_velocity;
    let speed = v.x.hypot(v.z) as f64;
    let ground = |p: [f32; 2]| g.ground_height(p[0] as f64, p[1] as f64) as f32 + LINE_LIFT_M;
    let here = r.shown_here_m();
    let limits = if shown == RacingLine::Line { Vec::new() } else { limits_from_here(g, r, here, speed) };
    let (mut out, mut from) = (Vec::new(), 0.0);
    for (i, w) in r.shown_line.windows(2).enumerate() {
        let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let mut s = (from / CHEVRON_GAP_M).ceil() * CHEVRON_GAP_M;
        while s < from + d {
            if s >= here - LINE_BEHIND_M && s <= here + LINE_AHEAD_M {
                let f = (s - from) / d;
                let dir = [(w[1][0] - w[0][0]) / d, (w[1][1] - w[0][1]) / d];
                let at = [w[0][0] + (w[1][0] - w[0][0]) * f, w[0][1] + (w[1][1] - w[0][1]) * f];
                let (y, ahead) = (ground(at), ground([at[0] + dir[0] * CHEVRON_SPAN_M, at[1] + dir[1] * CHEVRON_SPAN_M]));
                let limit = limits.get(i..i + 2).map_or(f64::MAX, |l| l[0] + (l[1] - l[0]) * f as f64);
                let brake = ((speed - limit) / BRAKE_BLEND_MPS + 0.5).clamp(0.0, 1.0) as f32;
                if shown != RacingLine::Braking || brake > 0.0 {
                    out.push(Chevron { at: [at[0], y, at[1]], dir: [dir[0] * CHEVRON_SPAN_M, ahead - y, dir[1] * CHEVRON_SPAN_M], brake });
                }
            }
            s += CHEVRON_GAP_M;
        }
        from += d;
        if from > here + LINE_AHEAD_M {
            break;
        }
    }
    out
}

fn limits_from_here(g: &Game, r: &Run, here_m: f32, speed: f64) -> Vec<f64> {
    use super::target::{limits_into, rejoin};
    let mut limits = r.brake_limit.clone();
    let at = g.car.vehicle.transform.origin;
    let (Some(car), Some(back)) = (&r.cue_car, rejoin(&r.shown_line, here_m, [at.x, at.z], speed as f32)) else { return limits };
    let end = back.first + back.path.len();
    let (Some(known_end), Some(height)) = (limits.get(back.joined.min(end)..end), r.ghost_height.get(back.first + 1..end + 1)) else { return limits };
    let grip: Vec<f32> = back.path.iter().map(|&p| road_grip(g, p)).collect();
    let live = limits_into(&back.path, height, &grip, car, known_end);
    limits[back.here..end].copy_from_slice(&live[back.here - back.first..]);
    limits
}

pub fn coin_points(g: &Game) -> Vec<[f32; 3]> {
    let Some(r) = g.systems.run().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving)) else { return Vec::new() };
    r.coins.iter().map(|p| [p[0], g.ground_height(p[0] as f64, p[1] as f64) as f32 + COIN_LIFT_M, p[1]]).collect()
}

pub fn ghost_alpha(distance_m: f64, near_m: f64, far_m: f64, near_alpha: f64) -> f32 {
    let u = ((distance_m - near_m) / (far_m - near_m).max(1e-6)).clamp(0.0, 1.0);
    (near_alpha + (1.0 - near_alpha) * u * u * (3.0 - 2.0 * u)) as f32
}

pub fn ghost_car(g: &Game) -> Option<&str> {
    let r = g.systems.run()?;
    ghost_motion(g).is_some().then_some(r.opponent.as_str())
}

struct SurfaceKeys {
    grass: &'static str,
    gravel: &'static str,
    tarmac: &'static str,
    ice: &'static str,
}

const GRIP: SurfaceKeys = SurfaceKeys { grass: "grass_grip", gravel: "gravel_grip", tarmac: "tarmac_grip", ice: "ice_grip" };
const SLIP_PEAK: SurfaceKeys = SurfaceKeys { grass: "grass_slip_peak", gravel: "gravel_slip_peak", tarmac: "tarmac_slip_peak", ice: "ice_slip_peak" };

fn on_ground(g: &Game, p: [f32; 2], keys: SurfaceKeys, snowy: bool) -> f64 {
    let (x, z) = (p[0] as f64, p[1] as f64);
    let surface = g.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(x, z));
    let c = &g.config;
    let ice = engine_sim::surface::ice_weight(snowy, surface.road, x, z, c.f64("ice_noise_freq_per_m"), c.f64("ice_noise_cutoff"));
    level::lerpf(engine_sim::tire::surface_blend(c.f64(keys.grass), c.f64(keys.gravel), c.f64(keys.tarmac), surface), c.f64(keys.ice), ice)
}

fn snowy(g: &Game) -> bool {
    g.config.f64("deep_snow_depth_m") > 0.0
}

fn road_grip(g: &Game, p: [f32; 2]) -> f32 {
    on_ground(g, p, GRIP, snowy(g)) as f32
}

pub(super) fn snowless_road_grip(g: &Game, p: [f32; 2]) -> f32 {
    on_ground(g, p, GRIP, false) as f32
}

fn weather_mult(cat: &config::Catalogue, c: &config::Config, weather: &str) -> f64 {
    cat.weather.iter().find(|w| w.get("id").and_then(Cv::as_str) == Some(weather)).and_then(|w| w.get("grip_mult")).and_then(Cv::as_str).map_or(1.0, |k| c.f64(k))
}

pub fn stock_car(cat: &config::Catalogue, authored: &config::Config, c: &config::Config, id: &str, weather: &str) -> Option<super::target::Car> {
    let f = fitting::field(cat, authored, c, &fitting::record(id, &[]))?;
    let mut car = sim_fielded(c, &f.cfg);
    car.grip *= weather_mult(cat, c, weather);
    Some(car)
}

struct NitrousHeat {
    cooling: f64,
    engine: f64,
    limit: f64,
    nitrous: f64,
}

fn nitrous_heat(c: &config::Config, cfg: &config::Config) -> NitrousHeat {
    let cooling = -c.f64("engine_cooling_retain_per_s").ln();
    NitrousHeat {
        cooling,
        engine: c.f64("engine_heat_c_per_s") * c.f64("run_sim_nitrous_rev_share"),
        limit: c.f64("overheat_temp_threshold_c") * cooling,
        nitrous: cfg.f64("nitrous_heat_c_per_s"),
    }
}

pub(super) fn nitrous_share(c: &config::Config, cfg: &config::Config) -> f64 {
    let h = nitrous_heat(c, cfg);
    if h.nitrous > 0.0 { ((h.limit - h.engine) / h.nitrous).clamp(0.0, 1.0) } else { 1.0 }
}

pub fn nitrous_hold_s(c: &config::Config, cfg: &config::Config) -> f64 {
    let h = nitrous_heat(c, cfg);
    let over = h.engine + h.nitrous - h.limit;
    if over > 0.0 { ((h.nitrous / over).ln() / h.cooling).max(0.0) } else { f64::INFINITY }
}

pub fn sim_fielded(c: &config::Config, cfg: &config::Config) -> super::target::Car {
    let boosted;
    let cfg = if cfg.f64("nitrous_boost_gain") > 0.0 {
        let mut b = cfg.clone();
        let _ = b.set_num("peak_torque", cfg.f64("peak_torque") * (1.0 + cfg.f64("nitrous_boost_gain") * nitrous_share(c, cfg)));
        boosted = b;
        &boosted
    } else {
        cfg
    };
    let awd = cfg.get("drive_mode").and_then(Cv::as_i64) == Some(1);
    let load_sens = cfg.f64("tire_load_sensitivity");
    let width = (cfg.f64("wheel_width_front") + cfg.f64("wheel_width_rear")) * 0.5;
    let load = engine_sim::tire::load_factor(cfg.f64("tire_ref_pressure"), load_sens, cfg.f64("mass") * 9.81 / 4.0, width);
    super::target::Car {
        mass_kg: cfg.f64("mass"),
        power_w: fitting::power_w(cfg) * c.f64("run_sim_power_frac"),
        drag: cfg.f64("drag_coefficient"),
        grip: (cfg.f64("wheel_friction_slip_front") + cfg.f64("wheel_friction_slip_rear")) * 0.5 * c.f64("run_sim_grip") * load,
        downforce: cfg.f64("downforce_front") + cfg.f64("downforce_rear"),
        load_sens,
        brake_n: 2.0 * cfg.f64("brake_torque") / cfg.f64("wheel_radius"),
        brake_grip: cfg.f64("brake_grip_mult"),
        driven: match cfg.get("drive_mode").and_then(Cv::as_i64) {
            _ if awd => 1.0,
            Some(2) => cfg.f64("weight_front") - WEIGHT_TRANSFER,
            _ => 1.0 - cfg.f64("weight_front") + WEIGHT_TRANSFER,
        }
        .clamp(0.3, 1.0),
        top_mps: fitting::top_speed_mps(cfg).min(fitting::limiter_mps(cfg)),
        roll: cfg.f64("rolling_resistance"),
        pull: pull_table(c, cfg),
        shift_s: cfg.f64("shift_time"),
        balance: None,
    }
}

const WEIGHT_TRANSFER: f64 = 0.12;
const LAUNCH_REVS: f64 = 0.5;

fn pull_table(c: &config::Config, cfg: &config::Config) -> Vec<super::target::Pull> {
    let gears: Vec<f64> = cfg.get("gear_ratios").and_then(Cv::as_list).into_iter().flatten().filter_map(Cv::as_f64).collect();
    let (r, mass, drag) = (cfg.f64("wheel_radius"), cfg.f64("mass"), cfg.f64("drag_coefficient"));
    let launch = cfg.f64("peak_torque_rpm") * LAUNCH_REVS;
    let at = |v: f64| {
        let in_gear = |(i, g): (usize, &f64)| {
            let ratio = g * cfg.f64("final_drive");
            let rpm = (v / r * ratio * 60.0 / std::f64::consts::TAU).max(launch);
            let spinning = (cfg.f64("engine_inertia") * ratio * ratio + cfg.f64("axle_inertia")) / (r * r);
            super::target::Pull { gear: i + 1, force_n: fitting::crank_nm(cfg, rpm).max(0.0) * ratio / r * c.f64("run_sim_power_frac"), mass_kg: mass + spinning }
        };
        let gain = |p: &super::target::Pull| (p.force_n - drag * v * v) / p.mass_kg;
        gears.iter().enumerate().map(in_gear).max_by(|a, b| gain(a).total_cmp(&gain(b))).unwrap_or_default()
    };
    (0..=fitting::top_speed_mps(cfg).ceil() as usize).map(|v| at(v as f64)).collect()
}

const GHOST_SAMPLE_S: f64 = 0.25;

pub fn ghost_motion(g: &Game) -> Option<(f64, super::ghost::Motion)> {
    if let Some(pose) = g.spectate_pose() {
        let r = g.systems.run().filter(|r| pose.stage == r.k)?;
        return ghost_motion_at(g, r, r.ghost_time_at(pose.t));
    }
    let r = g.systems.run().filter(|r| r.traps.is_none())?;
    if let Some(clock) = g.replay_clock() {
        return ghost_motion_at(g, r, r.ghost_time_at(clock));
    }
    matches!(r.phase, Phase::Countdown | Phase::Driving).then(|| ghost_motion_at(g, r, r.ghost_time()))?
}

fn ghost_motion_at(g: &Game, r: &Run, t: f64) -> Option<(f64, super::ghost::Motion)> {
    let at = |s: f64| super::target::at_time(&r.ghost_line, &r.pace, s);
    let (here, dir) = at(t)?;
    let (a, da) = at(t - GHOST_SAMPLE_S)?;
    let (b, db) = at(t + GHOST_SAMPLE_S)?;
    let yaw = |d: [f32; 2]| (-d[0]).atan2(-d[1]);
    let turned = (yaw(db) - yaw(da) + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let h = GHOST_SAMPLE_S as f32;
    let (v0, v1) = ((here[0] - a[0]).hypot(here[1] - a[1]) / h, (b[0] - here[0]).hypot(b[1] - here[1]) / h);
    let motion = super::ghost::Motion {
        at: here,
        yaw: yaw(dir),
        yaw_rate: turned / (2.0 * h),
        speed: (v0 + v1) * 0.5,
        accel: (v1 - v0) / h,
        grip: r.ghost_grip as f32 * road_grip(g, here),
        max_drift: physics::car::peak_grip_angle(on_ground(g, here, SLIP_PEAK, snowy(g))) as f32,
    };
    Some((t, motion))
}

pub fn ghost_tune(g: &Game) -> super::ghost::Tune {
    let f = |k: &str| g.config.f64(k) as f32;
    super::ghost::Tune { spring_hz: f("run_ghost_spring_hz"), damping: f("run_ghost_damping"), roll_per_g: f("run_ghost_roll_deg_per_g").to_radians(), pitch_per_g: f("run_ghost_pitch_deg_per_g").to_radians() }
}

fn points(gain: Option<i64>) -> String {
    gain.map_or(String::new(), |n| format!("{n:+} PI"))
}

impl Game {
    pub(crate) fn level_max(&self) -> i64 {
        self.config.f64("run_level_max") as i64
    }

    pub fn part_change(&self, id: &str, before: &Value, after: &Value) -> String {
        let line = fitting::change_line(&self.catalogue, &self.authored, &self.config, before, after);
        if line.is_empty() { fitting::part_label(&self.catalogue, id).1 } else { line }
    }

    pub(crate) fn run_bump(&mut self) {
        self.systems.run_rev += 1;
    }

    pub(crate) fn run_seed(&self) -> u64 {
        if let Some(fixed) = self.systems.run_seed {
            return fixed;
        }
        let s = self.run_stats();
        self.systems.launch_seed.wrapping_mul(SEED_MIX).rotate_left(31) ^ (self.tick_no as u64).wrapping_mul(SEED_MIX) ^ (s.runs as u64).wrapping_mul(SEED_MIX).rotate_left(17) ^ (self.profile.money as u64).rotate_left(5) ^ s.earned as u64
    }

    pub fn run_active(&self) -> bool {
        self.systems.run().is_some_and(|r| matches!(r.phase, Phase::Countdown | Phase::Driving))
    }

    pub fn run_driving(&self) -> bool {
        self.systems.run_screen == Screen::Stage && self.systems.run().is_some_and(|r| r.phase == Phase::Driving)
    }

    pub fn run_finishing(&self) -> bool {
        matches!(self.systems.run_screen, Screen::Finish | Screen::Waiting)
    }

    pub(crate) fn run_held(&self) -> bool {
        self.systems.run().is_some_and(|r| r.phase == Phase::Countdown)
    }

    fn is_starter(&self, id: &str) -> bool {
        self.authored.get("level_car_id").and_then(Cv::as_str) == Some(id)
    }

    pub fn opponents(&self) -> Vec<String> {
        self.ranked_opponents().into_iter().map(|(_, id)| id).collect()
    }

    pub(crate) fn ranked_opponents(&self) -> Vec<(Option<i64>, String)> {
        let ids = self.catalogue_ids().into_iter().filter(|id| !self.is_starter(id));
        let mut ranked: Vec<(Option<i64>, String)> = ids.map(|id| (self.stock_pi(&id), id)).collect();
        ranked.sort();
        ranked
    }

    pub fn entry_range(&self, opponent: &str) -> Option<[i64; 2]> {
        let (pi, tens) = (self.stock_pi(opponent)?, |pi: i64| (pi.div_euclid(10) * 10).max(0));
        let [mut min, max] = ["run_entry_min", "run_entry_max"].map(|share| tens((pi as f64 * self.config.f64(share)).round() as i64));
        let first = self.ranked_opponents().first().is_some_and(|(_, id)| id == opponent);
        if let Some(starter) = self.authored.get("level_car_id").and_then(Cv::as_str).filter(|_| first).and_then(|id| self.stock_pi(id)) {
            min = min.min(tens(starter));
        }
        Some([min, max])
    }

    pub fn off_range(&self, car: &str, opponent: &str) -> Option<i64> {
        self.pi_off_range(self.perf_of_car(car)?, opponent)
    }

    fn pi_off_range(&self, pi: i64, opponent: &str) -> Option<i64> {
        let [min, max] = self.entry_range(opponent)?;
        Some(if self.config.bool("run_entry_any_car") { 0 } else { (pi - max).max(0) + (pi - min).min(0) })
    }

    pub fn opponent_open(&self, id: &str) -> bool {
        self.is_opponent(id) && self.profile.models().any(|car| self.off_range(car, id) == Some(0))
    }

    pub(super) fn nearest_car(&self, opponent: &str) -> String {
        self.owned_ids().into_iter().rev().min_by_key(|car| self.off_range(car, opponent).map_or(i64::MAX, i64::abs)).unwrap_or_default()
    }

    fn is_opponent(&self, id: &str) -> bool {
        self.catalogue_ids().iter().any(|o| o == id) && !self.is_starter(id)
    }

    pub fn can_enter(&self, car: &str, opponent: &str) -> bool {
        self.owns(car) && self.is_opponent(opponent) && self.off_range(car, opponent) == Some(0)
    }

    pub fn owns(&self, id: &str) -> bool {
        self.profile.owns(id)
    }

    pub(crate) fn car_name(&self, id: &str) -> String {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("name")).and_then(Cv::as_str).unwrap_or(id).to_string()
    }

    pub(crate) fn owned_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.profile.models().map(String::from).collect();
        ids.sort_by_cached_key(|id| (self.perf_of_car(id), id.clone()));
        ids
    }

    pub fn catalogue_ids(&self) -> Vec<String> {
        self.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(Cv::as_str).map(String::from)).collect()
    }

    fn car_figures(&self, id: &str) -> String {
        let Some(f) = fitting::field(&self.catalogue, &self.authored, &self.config, &self.run_record(id)) else { return String::new() };
        let n = |x: f64| ui::number::grouped(x.round() as i64);
        format!("{} hp, {} kg, {}", n(fitting::power_w(&f.cfg) / fitting::W_PER_HP), n(f.cfg.f64("mass")), fitting::drive_text(f.drive_mode))
    }

    fn slots_text(&self, id: &str) -> String {
        match self.fitted_parts(id).len() {
            0 => "Stock".into(),
            1 => "1 part fitted".into(),
            n => format!("{n} parts fitted"),
        }
    }

    fn run_points(&self) -> Vec<[f32; 2]> {
        let Some(j) = self.level.as_ref().map(|l| &l.json) else { return vec![] };
        j["rallies"].as_array().into_iter().flatten().flat_map(|r| ["start", "finish"].into_iter().filter_map(move |k| Some([r[k]["x"].as_f64()? as f32, r[k]["z"].as_f64()? as f32]))).collect()
    }

    pub fn run_menu_boot(&mut self) {
        if self.systems.run_booted {
            return;
        }
        self.systems.run_booted = true;
        self.perf_warm();
        self.run_strip_parts();
        self.run_go_main();
        self.roam_resume_on_boot();
    }

    fn run_go_main(&mut self) {
        self.stop_stage_replay();
        let was_run = self.systems.end_run().is_some();
        self.clear_tapes();
        self.systems.forced_weather.clear();
        self.show(Screen::Main);
        self.systems.knocked = 0;
        if was_run || self.systems.run_scenic.is_none() {
            self.run_scenic();
        }
        self.run_bump();
    }

    pub(crate) fn run_restore_car(&mut self) {
        let id = fitting::car_id(self);
        if !id.is_empty() {
            fitting::switch_to(self, &id);
        }
        self.respawn_mend();
    }

    pub(crate) fn respawn_mend(&mut self) {
        self.end_wreck();
        self.car.damage.repair();
        self.car.damage.engine_temp = 0.0;
    }

    pub(crate) fn run_scenic(&mut self) {
        let pts = self.run_points();
        if pts.is_empty() {
            return;
        }
        let mut rng = super::rng::Rng::new(self.run_seed());
        let p = pts[rng.below(pts.len())];
        self.respawn_mend();
        self.place_car_on_road(p);
        self.systems.run_scenic = Some(p);
    }

    pub fn run_start(&mut self, id: &str, opponent: &str) -> bool {
        if !self.can_enter(id, opponent) {
            return false;
        }
        let mut params = Params::from_config(&self.config);
        let ranked = self.ranked_opponents();
        params.rally = ranked.iter().position(|(_, o)| o == opponent).unwrap_or(0);
        let pay_mult = self.pay_mult(ranked.get(params.rally).and_then(|r| r.0));
        fitting::switch_to(self, id);
        fitting::drive(self, self.run_record(id));
        self.respawn_mend();
        self.systems.start_run(Run::new(id, opponent, pay_mult, self.run_seed(), params));
        if !self.run_build_stage() {
            self.systems.end_run();
            self.run_restore_car();
            return false;
        }
        self.stat(|s| s.runs += 1);
        self.run_open_stage();
        true
    }

    pub(crate) fn run_strip_parts(&mut self) {
        self.profile.owned["parts"] = json!([]);
        fitting::apply(self);
    }

    fn run_build_stage(&mut self) -> bool {
        self.with_run(|game, run| game.run_place_stage(run)).unwrap_or(false)
    }

    pub(crate) fn road_map(&self) -> Option<Arc<RoadMap>> {
        let roads = &self.streamer.as_ref()?.terrain.bake.roads;
        Some(self.systems.road_map.get_or_init(|| Arc::new(RoadMap::of(roads))).clone())
    }

    fn ghost_car_for(&self, run: &Run) -> Option<super::target::Car> {
        let mut car = stock_car(&self.catalogue, &self.authored, &self.config, &run.opponent, run.params.weather_for(run.k))?;
        car.ease(self.rival_effort(run)?);
        let races_before = (0..run.k).filter(|&k| run.params.is_boss(k)).count() as f64;
        car.grip *= (self.config.f64("run_ghost_grip") + races_before * self.config.f64("run_ghost_grip_step")).min(1.0);
        Some(car)
    }

    fn ghost_pace(&self, ghost: &super::target::Car, line: &[[f32; 2]], height: &[f32]) -> Vec<f64> {
        let grip: Vec<f32> = line.iter().map(|&p| road_grip(self, p)).collect();
        super::target::times(line, height, &grip, ghost)
    }

    fn run_place_stage(&mut self, run: &mut Run) -> bool {
        self.set_world_snow(run.params.weather_for(run.k) == crate::world_systems::weather::SNOW);
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return false };
        let roads = &terrain.bake.roads;
        let Some(map) = self.road_map() else { return false };
        let pos = &map.pos;
        if pos.len() < 2 {
            return false;
        }
        let target = run.params.stage_m(run.k) as f32;
        let (clear, tail) = (run.params.clear_m, run.params.tail_m);
        let height: Vec<f32> = pos.iter().map(|p| terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
        let g = Graph { pos, adj: &map.adj, height: &height };
        let spent = std::mem::take(&mut run.spent);
        let mut rng = run.stage_rng();
        let rally = run.params.rally;
        let mut find = |target: f32| {
            let mut fallback = None;
            for _ in 0..START_TRIES {
                let from = rng.below(pos.len());
                if let Some(st) = stage::build(&g, from, None, target + models::start_lines::LEN as f32, clear, tail, &spent, &mut rng).and_then(|st| stage::start_on_straight(&g, st)) {
                    if rally != 0 || stage::mostly_downhill(&g, &st.ids) {
                        return Some(st);
                    }
                    fallback.get_or_insert(st);
                }
            }
            fallback
        };
        (run.traps, run.laps) = (None, 1);
        let found = if run.params.has_traps(run.k) {
            let c = &self.config;
            let (most, tries) = (c.f64("run_traps") as usize, c.f64("run_trap_route_tries") as usize);
            let (step, longest) = (c.f64("run_trap_extend_m").max(1.0) as f32, c.f64("run_trap_longest_m") as f32);
            let lengths = std::iter::successors(Some(target), |m| Some(m + step).filter(|m| *m <= longest));
            let mut best: Option<(stage::Stage, Course)> = None;
            for st in lengths.flat_map(|m| std::iter::repeat_n(m, tries.max(1))).filter_map(&mut find) {
                let h: Vec<f32> = st.ids.iter().map(|&i| height[i]).collect();
                let line = super::target::racing_line(&st.line, &stage::widths(&roads.sw, &st.ids), self.shown_line());
                let course = self.trap_course(run, &line, &h);
                let full = course.traps.len() >= most;
                if best.as_ref().is_none_or(|b| course.traps.len() > b.1.traps.len()) {
                    best = Some((st, course));
                }
                if full {
                    break;
                }
            }
            best.map(|(st, course)| (st, Some(course)))
        } else {
            let raced = if run.params.is_boss(run.k) { self.boss_race(run, &g) } else { None };
            raced.or_else(|| find(target)).map(|st| (st, None))
        };
        run.spent = spent;
        let Some((stage, traps)) = found else {
            crate::log::warn(&format!("rally run: no {target} m stage found in {START_TRIES} tries"));
            return false;
        };
        run.spent.extend(stage::road_of(&g, &stage.ids));
        let a = stage.line[0];
        let b = stage.line[HEADING_LOOKAHEAD.min(stage.line.len() - 1)];
        let dir = [b[0] - a[0], b[1] - a[1]];
        let back = self.config.f64("run_start_back_m") as f32 / dir[0].hypot(dir[1]).max(1e-6);
        let start = [a[0] - dir[0] * back, a[1] - dir[1] * back];
        let h: Vec<f32> = stage.ids.iter().map(|&i| height[i]).collect();
        let weather = run.params.weather_for(run.k);
        let c = &self.config;
        let line = super::target::Line { margin_m: c.f64("run_line_margin_m") as f32, ..self.shown_line() };
        let widths = stage::widths(&roads.sw, &stage.ids);
        let raced: Vec<[f32; 2]> = std::iter::once(start).chain(super::target::racing_line(&stage.line, &widths, line)).collect();
        run.shown_line = super::target::racing_line(&stage.line, &widths, self.shown_line());
        let raced_h: Vec<f32> = h.first().copied().into_iter().chain(h.iter().copied()).collect();
        let Some(ghost) = self.ghost_car_for(run) else { return false };
        let pace = self.ghost_pace(&ghost, &raced, &raced_h);
        let cue_car = self.cue_car(&self.fitted, weather);
        run.brake_limit = self.braking_points(&run.shown_line, &h, &cue_car);
        run.cue_car = Some(cue_car);
        run.ghost_line = raced;
        run.ghost_height = raced_h;
        run.ghost_grip = ghost.grip;
        self.set_tapes(&stage, run.k + 1, &widths);
        if let Some(course) = &traps {
            self.show_traps(&stage, course, &widths);
        }
        self.stand_at_start(run, start, dir);
        self.car.damage.hp = self.car.damage.hp.max(LIMPING_HP);
        self.systems.forced_weather = run.params.weather_for(run.k).to_string();
        let once = (stage.line.len() - 1) / run.laps + 1;
        let coins = super::target::bend_coins(&stage.line[..once], &widths[..once], &run.ghost_line[1..=once], self.config.f64("run_coin_bend_radius_m"), run.params.coin_gap_m as f32, self.config.f64("run_coin_edge_m") as f32, self.config.f64("run_coin_line_clear_m") as f32);
        run.traps = traps;
        run.begin_stage(stage, pace);
        run.set_coins(coins);
        true
    }

    fn boss_race(&self, run: &mut Run, g: &Graph) -> Option<stage::Stage> {
        use super::loops;
        let c = &self.config;
        let nth = run.k / run.params.boss_every;
        let lap = loops::pick(&loops::find(g, &loops::Params::from_config(c)), &mut super::rng::Rng::new(run.seed), nth)?;
        run.laps = loops::laps(self.boss_lap_s(run, g, &lap)?, 60.0 * (c.f64("run_boss_race_min") + nth as f64 * c.f64("run_boss_race_step_min")));
        Some(loops::race(g, &lap, run.laps))
    }

    fn boss_lap_s(&self, run: &Run, g: &Graph, lap: &super::loops::Loop) -> Option<f64> {
        let two = super::loops::race(g, lap, 2);
        let line = super::target::Line { margin_m: self.config.f64("run_line_margin_m") as f32, ..self.shown_line() };
        let widths = stage::widths(&self.streamer.as_ref()?.terrain.bake.roads.sw, &two.ids);
        let height: Vec<f32> = two.ids.iter().map(|&i| g.height[i]).collect();
        let pace = self.ghost_pace(&self.ghost_car_for(run)?, &super::target::racing_line(&two.line, &widths, line), &height);
        Some(pace.last()? - pace[lap.ids.len()])
    }

    pub(super) fn cue_car(&self, fitted: &config::Config, weather: &str) -> super::target::Car {
        let mut own = sim_fielded(&self.config, fitted);
        own.balance = Some(self.balance(fitted, &own));
        own.grip *= weather_mult(&self.catalogue, &self.config, weather) * self.config.f64("run_draw_brake_grip");
        own
    }

    fn shown_line(&self) -> super::target::Line {
        let c = &self.config;
        super::target::Line { margin_m: c.f64("run_draw_line_margin_m") as f32, iters: c.f64("run_line_iters") as usize, shortness: c.f64("run_line_shortness") as f32 }
    }

    fn untuned_car(&self, weather: &str) -> super::target::Car {
        let mut owned = self.profile.owned.clone();
        owned["tuning"] = json!({});
        let mut untuned = fitting::field(&self.catalogue, &self.authored, &self.config, &owned).map_or_else(|| self.fitted.clone(), |f| f.cfg);
        let _ = untuned.set_num("nitrous_boost_gain", 0.0);
        self.cue_car(&untuned, weather)
    }

    pub fn trap_car(&self, run: &Run) -> super::target::Car {
        self.untuned_car(run.params.weather_for(run.k))
    }

    fn trap_course(&self, run: &Run, line: &[[f32; 2]], height: &[f32]) -> Course {
        use super::speed_traps::{along, at_skill, rising, spots, Placing, PERFECT, SLOPPY};
        let grip: Vec<f32> = line.iter().map(|&p| road_grip(self, p)).collect();
        let c = &self.config;
        let weather = run.params.weather_for(run.k);
        let car = self.trap_car(run);
        let mut shared = stock_car(&self.catalogue, &self.authored, c, &run.opponent, weather).unwrap_or_else(|| car.clone());
        shared.grip *= c.f64("run_draw_brake_grip");
        let shared_speeds = |skill: f64| at_skill(line, height, &grip, &shared, skill);
        let speeds = |skill: f64| at_skill(line, height, &grip, &car, skill);
        let spots = spots(&along(line), &shared_speeds(PERFECT), &shared_speeds(SLOPPY), Placing { most: c.f64("run_traps") as usize, apart_m: c.f64("run_trap_apart_m"), least_gap: c.f64("run_trap_least_gap") });
        let targets = rising(&spots, &speeds(c.f64("run_trap_skill")), &speeds(c.f64("run_trap_skill_last")));
        Course::new(line, &spots, &targets)
    }

    fn speed_log(&self, run: &Run) -> Option<super::speed_traps::StageLog> {
        let (stage, s) = (run.stage.as_ref()?, self.streamer.as_ref()?);
        let weather = run.params.weather_for(run.k);
        let height: Vec<f32> = stage.line.iter().map(|p| s.terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
        let grip: Vec<f32> = run.shown_line.iter().map(|&p| road_grip(self, p)).collect();
        Some(super::speed_traps::StageLog {
            car: run.car.clone(),
            pi: self.perf_of(&self.profile.owned)?,
            weather: weather.to_string(),
            stage: run.k + 1,
            clock_s: run.elapsed_s,
            penalty_s: run.penalty_s,
            hp: self.hp_fraction() as f64,
            nitrous: self.fitted.f64("nitrous_boost_gain") > 0.0,
            along_m: super::speed_traps::along(&run.shown_line),
            driven_mps: run.first_pass.speeds(stage.line.len()),
            simulated_mps: super::speed_traps::simulate(&run.shown_line, &height, &grip, &self.untuned_car(weather)),
        })
    }

    pub(super) fn write_speed_log(&self, run: &Run) {
        let Some(path) = &self.systems.speed_log else { return };
        let Some(log) = self.speed_log(run) else { return };
        if let Err(e) = log.append(path) {
            crate::log::warn(&format!("speed log {}: {e}", path.display()));
        }
    }

    fn balance(&self, cfg: &config::Config, own: &super::target::Car) -> super::target::Balance {
        let axle = |end: &str, weight: f64, brakes: f64| {
            let of = |field: &str| cfg.f64(&format!("{field}_{end}"));
            let load = engine_sim::tire::load_factor(cfg.f64("tire_ref_pressure"), own.load_sens, own.mass_kg * 9.81 * weight / 2.0, of("wheel_width"));
            super::target::Axle { weight, downforce: of("downforce"), grip: of("wheel_friction_slip") * self.config.f64("run_sim_grip") * load / own.grip, brakes }
        };
        let (weight, brakes) = (cfg.f64("weight_front"), cfg.f64("brake_bias_front"));
        let wheels = &self.car.vehicle.params;
        let ends = wheels.iter().map(|w| w.hardpoint.z).fold((f32::MAX, f32::MIN), |(a, b), z| (a.min(z), b.max(z)));
        let below = wheels.iter().map(|w| w.rest_length - w.ride_compression + w.radius - w.hardpoint.y).sum::<f32>() / wheels.len() as f32;
        let lever = cfg.f64("com_height") + below as f64 * cfg.f64("wheel_roll_influence");
        super::target::Balance { front: axle("front", weight, brakes), rear: axle("rear", 1.0 - weight, 1.0 - brakes), dive: lever / (ends.1 - ends.0) as f64 }
    }

    fn braking_points(&self, line: &[[f32; 2]], height: &[f32], own: &super::target::Car) -> Vec<f64> {
        let grip: Vec<f32> = line.iter().map(|&p| road_grip(self, p)).collect();
        super::target::limits(line, height, &grip, own)
    }

    pub(crate) fn run_retuned(&mut self) {
        let (Some(run), Some(s)) = (self.systems.run(), &self.streamer) else { return };
        let Some(stage) = &run.stage else { return };
        let height: Vec<f32> = stage.line.iter().map(|p| s.terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
        let cue_car = self.cue_car(&self.fitted, run.params.weather_for(run.k));
        let limit = self.braking_points(&run.shown_line, &height, &cue_car);
        if let Some(run) = self.systems.run_mut() {
            run.brake_limit = limit;
            run.cue_car = Some(cue_car);
        }
    }

    fn set_tapes(&mut self, stage: &stage::Stage, number: usize, widths: &[f32]) {
        let c = &self.config;
        let tapes = stage::tapes(stage, widths, c.f64("run_tape_offset_m") as f32, c.f64("run_tape_half_m") as f32, c.f64("run_tape_crowd_behind_m") as f32);
        let r = c.f64("run_tape_half_m") * CROWD_SPREAD;
        let mut groups = self.show_lines(&self.stage_lines(stage), Some(number));
        groups.extend(tapes.iter().map(|t| crate::spectators::GroupDef { x: t.crowd[0] as f64, z: t.crowd[1] as f64, r, n: crate::world_systems::rallies::CROWD_N, on_road: true }));
        self.systems.run_tapes = tapes;
        if let Some(s) = self.spectators.as_mut() {
            s.set_extra(groups, &mut self.world);
        }
    }

    fn stand_at_start(&mut self, run: &Run, ghost: [f32; 2], dir: [f32; 2]) {
        let mine = self.behind_ghost(ghost, dir, &run.car);
        self.place_car_facing([mine[0] as f64, mine[1] as f64], dir);
        self.end_wreck();
        self.car.damage.damper_wear = [0.0; 4];
        self.car.damage.restart_wear_luck();
        self.car.drivetrain.engine.rng.seed(0);
        self.car.damage.engine_temp = 0.0;
        self.course_afresh();
        self.systems.attempt = Attempt::after_earning(self.systems.stunts.earned);
    }

    fn stage_lines(&self, stage: &stage::Stage) -> Vec<(i64, f64, f64, f64)> {
        let seeds = crate::world::line_seeds();
        let n = stage.line.len();
        let at = |i: usize, j: usize, end: &str| {
            let (a, b) = (stage.line[i], stage.line[j]);
            let seed = crate::world_systems::rallies::variant_for(&format!("{:?}", stage.line[0]), end, &seeds)?;
            Some((seed, a[0] as f64, a[1] as f64, ((a[0] - b[0]) as f64).atan2((a[1] - b[1]) as f64)))
        };
        if n < 2 {
            return Vec::new();
        }
        let far = |mut ids: Box<dyn Iterator<Item = usize> + '_>, from: usize| ids.find(|&i| (stage.line[i][0] - stage.line[from][0]).hypot(stage.line[i][1] - stage.line[from][1]) >= models::start_lines::LEN as f32 / 2.0);
        let start = at(0, far(Box::new(0..n), 0).unwrap_or(n - 1), "start");
        let laps = stage.ids[0] == stage.ids[n - 1];
        let finish = if laps { None } else { at(n - 1, far(Box::new((0..n).rev()), n - 1).unwrap_or(0), "finish") };
        [start, finish].into_iter().flatten().collect()
    }

    fn clear_tapes(&mut self) {
        self.systems.run_tapes.clear();
        self.show_rally();
    }

    pub(crate) fn tick_run(&mut self) {
        if self.systems.run_screen == Screen::Intro {
            return self.tick_intro();
        }
        if matches!(self.systems.run_screen, Screen::Roadmap | Screen::Ready) {
            return;
        }
        let changed = self.with_run(|game, run| {
            let wrecked = game.driverless();
            let t = game.car.vehicle.transform.origin;
            let had = run.coins_got;
            let penalty_s = run.penalty_s;
            let counting = (run.phase == Phase::Countdown).then_some(run.countdown_s);
            let beaten = run.traps.as_ref().map_or(0, Course::beaten);
            run.speed_mps = game.car.vehicle.linear_velocity.length() as f64;
            let changed = run.tick(DT, [t.x, t.z], wrecked, || game.settle_stunts());
            if !changed && run.phase == Phase::Driving && !run.off_route() {
                let v = game.car.vehicle.linear_velocity;
                run.first_pass.reach(run.progress, v.x.hypot(v.z));
            }
            let full = run.params.countdown_s;
            if let Some(id) = counting.filter(|_| !run.launching()).and_then(|before| countdown_sound(before.min(full), run.countdown_s, full)) {
                game.audio.play_shared(id);
            }
            if run.penalty_s > penalty_s {
                game.hear_driving("penalty");
            }
            let now_beaten = run.traps.as_ref().map_or(0, Course::beaten);
            if now_beaten > beaten {
                game.lobby_do(|l| l.tickets(run.k, now_beaten));
                game.audio.play_beep(game.config.f64("trap_sfx_freq_hz"), game.config.f64("stunt_sfx_duration_s"), 0.0);
            }
            if run.coins_got > had {
                let n = run.coins_got - had;
                game.stat(|s| s.add("coins", n as f64));
                let text = if n > 1 { format!("Coins x{n} +{}", money(n * run.coin_value())) } else { format!("Coin +{}", money(run.coin_value())) };
                game.systems.stunts.say(text, game.config.f64("stunt_message_s"));
                game.audio.play_beep(game.config.f64("stunt_sfx_freq_hz"), game.config.f64("stunt_sfx_duration_s"), 0.0);
            }
            changed.then_some(run.phase)
        });
        match changed.flatten() {
            Some(Phase::Cleared | Phase::Over(_)) => self.end_stage(StageEnd::Driven),
            Some(phase) => self.hear_phase(phase),
            None => {}
        }
    }

    fn run_finish_stats(&mut self, run: &mut Run, won: bool) {
        if std::mem::replace(&mut run.stats_counted, true) {
            return;
        }
        self.flush_driving();
        let mut s = self.run_stats();
        let cleared = run.k as i64 + if matches!(run.phase, Phase::Victory) { 1 } else { 0 };
        s.stages += cleared;
        s.best_stage = s.best_stage.max(cleared);
        s.earned += run.earned;
        s.wins += won as i64;
        self.save_stats(&s);
        self.forget_ended_run(run);
    }

    pub fn run_key(&mut self, key: &str) {
        if self.roaming() {
            return self.roam_key(key);
        }
        if self.mp_key(key) || self.lobby_key(key) {
            return;
        }
        match (self.systems.run_screen, key) {
            (Screen::Main, "roam") => self.roam_start(),
            (Screen::Main, "start") if self.systems.lobby().is_none() && self.saved_run().is_some() => self.run_goto(Screen::Resume),
            (Screen::Main, "start") => {
                if self.systems.lobby().is_none() {
                    self.discard_saved_run();
                }
                self.systems.run_opponent.clear();
                self.run_goto(Screen::Opponents);
            }
            (Screen::Resume, "continue") => self.run_resume(),
            (Screen::Resume, "new") => {
                self.discard_saved_run();
                self.systems.run_opponent.clear();
                self.run_goto(Screen::Opponents);
            }
            (Screen::Resume, "back") => self.run_goto(Screen::Main),
            (Screen::Main, "garage") => {
                self.systems.parts_car.clear();
                self.run_goto(Screen::Garage);
            }
            (Screen::Main, "stats") => self.run_goto(Screen::Stats),
            (Screen::Main, "quit_game") => self.systems.quit = self.systems.can_quit,
            (Screen::Opponents | Screen::Garage | Screen::Stats, "back") => self.run_goto(Screen::Main),
            (Screen::Cars, "back") => self.run_goto(Screen::Opponents),
            (Screen::Parts, "back") if self.systems.popup.is_none() => {
                if !self.close_part_group() {
                    self.run_goto(self.systems.parts_from);
                }
            }
            (Screen::Opponents, k) => {
                if let Some(id) = k.strip_prefix("opp:").filter(|id| self.is_opponent(id)) {
                    self.systems.run_opponent = id.to_string();
                    self.systems.parts_car = self.nearest_car(id);
                    self.run_goto(Screen::Cars);
                }
            }
            (Screen::Cars, k) => {
                if let Some(car) = k.strip_prefix(&format!("{FIT_PARTS}:car:")) {
                    self.open_parts(car, Screen::Cars);
                } else if let Some(id) = k.strip_prefix("car:") {
                    let (id, opponent) = (id.to_string(), self.systems.run_opponent.clone());
                    self.run_start(&id, &opponent);
                }
            }
            (Screen::Garage, k) => {
                if let Some(car) = k.strip_prefix("car:") {
                    self.open_parts(car, Screen::Garage);
                }
            }
            (Screen::Parts, k) => self.parts_key(k),
            (Screen::Engines, k) => self.engines_key(k),
            (Screen::Intro, "go") => self.close_intro(),
            (Screen::Roadmap, "quit") => self.run_quit(),
            (Screen::Roadmap, "go") => self.run_goto(Screen::Ready),
            (Screen::Ready, "go") => {
                self.car.drivetrain.engine.reset();
                self.run_goto(Screen::Stage)
            }
            (Screen::Finish, "continue") => {
                let next = if self.start_stage_replay() { Screen::Replay } else { Screen::Cleared };
                self.run_goto(next);
            }
            (Screen::Replay, "continue") => {
                self.stop_stage_replay();
                self.run_goto(Screen::Cleared);
            }
            (Screen::Cleared, "continue") if self.systems.lobby().is_some() => self.run_goto(Screen::Leaderboard),
            (Screen::Cleared, "continue") => self.run_after_stage(),
            (Screen::Leaderboard, "continue") => self.leaderboard_continue(),
            (Screen::Upgrades, k) => self.upgrades_key(&k.to_string()),
            (Screen::Failed | Screen::Finish, "retry") if self.systems.lobby().is_none() => self.run_retry(),
            (Screen::Stage, RESTART_STAGE) if self.systems.lobby().is_none() => self.end_stage(StageEnd::Restart),
            (Screen::Failed, "give_up") => self.end_stage(StageEnd::GiveUp),
            (Screen::Over | Screen::Victory, "menu") => self.run_leave(),
            (Screen::Victory, "garage") if self.systems.run_gift.is_some() => {
                self.run_leave();
                self.systems.parts_car = self.systems.run_gift_last.clone();
                self.run_goto(Screen::Garage);
            }
            _ => {}
        }
    }

    fn run_leave(&mut self) {
        self.systems.run_gift_last = self.systems.run_gift.take().unwrap_or_default();
        self.run_restore_car();
        self.run_go_main();
    }

    pub(crate) fn abandon_to_menu(&mut self) {
        if let Some(mut lobby) = self.systems.leave_lobby() {
            let out = lobby.leave();
            self.systems.net_out.extend(out);
            self.systems.net_cmd = Some(crate::world_systems::NetCmd::Leave);
        }
        self.roam_leave();
        if self.systems.run().is_some() {
            self.run_restore_car();
            self.run_go_main();
        }
    }

    fn open_parts(&mut self, car: &str, from: Screen) {
        if !self.owns(car) {
            return;
        }
        self.systems.parts_car = car.to_string();
        self.systems.parts_from = from;
        self.reset_part_group();
        self.run_goto(Screen::Parts);
    }

    fn parts_key(&mut self, key: &str) {
        let car = self.systems.parts_car.clone();
        if let Some(part) = key.strip_prefix("part:") {
            self.systems.part_cursor = key.to_string();
            let bought = self.bought_parts(&car).iter().any(|b| b == part);
            if part == fitting::SWAP {
                self.open_engines();
            } else if bought {
                self.toggle_part(&car, part);
            } else if self.profile.money >= self.part_price(&car, part) {
                self.systems.popup = Some(Popup::BuyPart(part.to_string()));
            }
        } else if let Some(name) = key.strip_prefix(GROUP_KEY) {
            self.systems.part_group = Some(name.to_string());
        } else if key == "run:buy" {
            if let Some(Popup::BuyPart(part)) = self.systems.popup.take() {
                self.buy_part(&car, &part);
            }
        } else if key == "run:cancel" || key == "back" {
            self.systems.popup = None;
        } else {
            return;
        }
        self.run_bump();
    }

    fn reset_part_group(&mut self) {
        self.systems.part_group = None;
        self.systems.part_cursor.clear();
    }

    fn close_part_group(&mut self) -> bool {
        let Some(name) = self.systems.part_group.take() else { return false };
        self.systems.part_cursor = format!("{GROUP_KEY}{name}");
        self.run_bump();
        true
    }

    fn open_engines(&mut self) {
        self.systems.engine_cursor.clear();
        self.run_goto(Screen::Engines);
    }

    fn engines_key(&mut self, key: &str) {
        let car = self.systems.parts_car.clone();
        if let Some(donor) = key.strip_prefix(ENGINE_KEY) {
            self.systems.engine_cursor = key.to_string();
            let part = fitting::swap_part(donor);
            if self.fit_engine(&car, donor) {
                return self.run_goto(Screen::Parts);
            }
            if !self.swap_donors(&car).iter().any(|d| d == donor) || self.bought_engine(&car, donor).is_some() || self.profile.money < self.part_price(&car, &part) {
                return;
            }
            self.systems.popup = Some(Popup::BuyPart(part));
        } else if key == "run:buy" {
            if let Some(Popup::BuyPart(part)) = self.systems.popup.take() {
                if self.buy_part(&car, &part) && self.fitted_parts(&car).contains(&part) {
                    return self.run_goto(Screen::Parts);
                }
            }
        } else if self.systems.popup.is_some() && (key == "run:cancel" || key == "back") {
            self.systems.popup = None;
        } else if key == "back" {
            return self.run_goto(Screen::Parts);
        } else {
            return;
        }
        self.run_bump();
    }

    fn engines_page(&self, page: &mut RunPage) {
        let car = &self.systems.parts_car;
        let now = self.run_record(car);
        let fitted = fitting::swap_donor(&now).and_then(|d| self.engine_id(d));
        let full = !self.has_free_slot(car, fitting::SWAP);
        let row = |donor: &str, desc: String| {
            let engine = fitting::engine_of(&self.catalogue, donor).and_then(|e| e.get("name")).and_then(config::Value::as_str).unwrap_or_default();
            Entry::new(&format!("{ENGINE_KEY}{donor}"), engine).icon("engine_swap").desc(&desc)
        };
        let own = row(car, "The car's own engine".into()).perf(&self.perf_of(&fitting::without_part(&now, &fitting::swap_part(fitting::swap_donor(&now).unwrap_or(car)))).map_or(String::new(), |p| format!("PI {p}")));
        let own = match fitted {
            None => own.value("Fitted", Role::Green),
            Some(_) => own.value("Owned", Role::Ink),
        };
        let others = self.engine_choices(car).into_iter().map(|(donor, owned)| {
            let part = fitting::swap_part(&donor);
            let perf = self.perf_of(&fitting::with_part(&now, &part, 1)).map_or(String::new(), |p| format!("PI {p}"));
            let e = row(&donor, format!("From the {}", self.car_name(&donor))).perf(&perf);
            if fitted.is_some() && fitted == self.engine_id(&donor) {
                e.value("Fitted", Role::Green)
            } else if !owned {
                e.value("Locked", Role::Muted).greyed()
            } else if self.bought_engine(car, &donor).is_some() {
                let e = e.value(if full { "Owned, no free slot" } else { "Owned" }, Role::Ink);
                if full { e.greyed() } else { e }
            } else {
                let price = self.part_price(car, &part);
                let e = e.value(&money(price), Role::Money);
                if price > self.profile.money { e.greyed() } else { e }
            }
        });
        page.list = true;
        page.title = format!("{} engine", self.car_name(car));
        page.header = vec!["Engines".into()];
        page.header_roles = vec![Role::Muted];
        page.entries = std::iter::once(own).chain(others).collect();
        let cursor = if self.systems.engine_cursor.is_empty() { page.entries.iter().position(|e| e.extra == "Fitted") } else { page.entries.iter().position(|e| e.key == self.systems.engine_cursor) };
        page.selected = cursor.unwrap_or(0);
        page.footer = vec![Entry::new("back", "Back")];
        page.back_key = Some("back".into());
        if let Some(Popup::BuyPart(p)) = &self.systems.popup {
            page.confirm = Some(self.buy_confirm(car, p));
        }
    }

    fn buy_confirm(&self, car: &str, part: &str) -> ConfirmSpec {
        let price = money(self.part_price(car, part));
        let record = self.run_record(car);
        let (title, mut body) = if let Some(donor) = fitting::donor_in(part) {
            let engine = fitting::shop_label(&self.catalogue, part).0;
            (format!("Buy {engine}?"), format!("The engine and gearbox from the {}, for the {}, {price}.", self.car_name(donor), self.car_name(car)))
        } else {
            let (label, blurb) = fitting::shop_label(&self.catalogue, part);
            let drawback = fitting::drawback(&self.catalogue, part);
            let mut body = format!("{label} for the {}, {price}. {blurb}", self.car_name(car));
            if !drawback.is_empty() {
                body.push_str(&format!(" Drawback: {}.", fitting::mid_sentence(&drawback)));
            }
            (format!("Buy {}?", fitting::mid_sentence(&label)), body)
        };
        if !self.has_free_slot(car, part) {
            body.push_str(" No free slot: it stays unfitted until you take a part off.");
        }
        let stats = super::compare::sheet(self, &record, &fitting::with_part(&record, part, self.part_level(part)));
        ConfirmSpec { title, body, stats, actions: vec![Action::new("Back", "run:cancel"), Action::new("Buy", "run:buy")], default_index: 1, back_index: 0 }
    }

    fn rallies_note(&self, car: &str) -> Option<(String, Role)> {
        self.perf_of_car(car)?;
        let open: Vec<String> = self.opponents().iter().enumerate().filter(|(_, id)| self.can_enter(car, id)).map(|(n, _)| (n + 1).to_string()).collect();
        Some(match open.as_slice() {
            [] => ("Can't enter any rally".into(), Role::Muted),
            [one] => (format!("Can enter rally {one}"), Role::Green),
            many => (format!("Can enter rallies {}", many.join(", ")), Role::Green),
        })
    }

    fn parts_page(&self, page: &mut RunPage) {
        let car = &self.systems.parts_car;
        let (bought, fitted) = (self.bought_parts(car), self.fitted_parts(car));
        page.list = true;
        page.slots_pi = self.perf_text(car);
        page.slots_total = points(self.fitted_gain(car));
        page.slots_note = self.rallies_note(car);
        page.slots = (0..self.part_slots())
            .map(|i| match fitted.get(i) {
                Some(p) => Entry::new("", &fitting::shop_label(&self.catalogue, p).0).icon(&fitting::part_icon(&self.catalogue, p)).perf(&points(self.part_gain(car, p))),
                None => Entry::new("", "Empty slot"),
            })
            .collect();
        let on_car = |p: &String| fitted.iter().any(|f| f == p || *p == fitting::SWAP && fitting::part_type(f) == fitting::SWAP);
        let groups = fitting::groups(&self.catalogue, &fitting::shop_items(&self.catalogue, car));
        let open = groups.iter().find(|g| Some(&g.name) == self.systems.part_group.as_ref());
        page.title = self.car_name(car);
        page.header = vec![open.map_or("Parts".to_string(), |g| format!("{} parts", g.name))];
        page.header_roles = vec![Role::Muted];
        if let Some(g) = open {
            page.id = format!("{}:{}", page.id, g.name);
        }
        let cards = groups.iter().filter(|_| open.is_none()).map(|g| match g.parts.iter().filter(|p| on_car(p)).count() {
            0 => group_entry(g),
            n => group_entry(g).value(&format!("{n} fitted"), Role::Green),
        });
        page.entries = open
            .map_or(&[][..], |g| &g.parts)
            .iter()
            .map(|p| {
                let gain = points(self.part_gain(car, p));
                let gain = if *p == fitting::SWAP && !on_car(p) && !gain.is_empty() { format!("Up to {gain}") } else { gain };
                let e = Entry::new(&format!("part:{p}"), &fitting::shop_label(&self.catalogue, p).0).icon(&fitting::part_icon(&self.catalogue, p)).perf(&gain);
                if on_car(p) {
                    e.value("Fitted", Role::Green)
                } else if *p == fitting::SWAP {
                    e
                } else if bought.contains(p) {
                    let full = !self.has_free_slot(car, p);
                    let e = e.value(if full { "Owned, no free slot" } else { "Owned" }, Role::Ink);
                    if full { e.greyed() } else { e }
                } else {
                    let price = self.part_price(car, p);
                    let e = e.value(&money(price), Role::Money);
                    if price > self.profile.money { e.greyed() } else { e }
                }
            })
            .chain(cards)
            .collect();
        page.selected = page.entries.iter().position(|e| e.key == self.systems.part_cursor).unwrap_or(0);
        page.footer = vec![Entry::new("back", "Back")];
        page.back_key = Some("back".into());
        if let Some(Popup::BuyPart(p)) = &self.systems.popup {
            page.confirm = Some(self.buy_confirm(car, p));
        }
    }

    pub(crate) fn run_goto(&mut self, s: Screen) {
        self.show(s);
        self.run_bump();
    }

    fn show(&mut self, s: Screen) {
        self.systems.popup = None;
        self.systems.run_screen = s;
    }

    fn run_won(&mut self, run: &mut Run) -> Screen {
        self.profile.money += run.victory_bonus;
        self.run_finish_stats(run, true);
        if self.win_car(&run.opponent) {
            self.systems.run_gift = Some(run.opponent.clone());
        }
        self.audio.play_shared("won");
        Screen::Victory
    }

    fn win_car(&mut self, id: &str) -> bool {
        let new = !self.owns(id);
        if new {
            self.profile.cars.push(json!(id));
        }
        new
    }

    fn run_after_stage(&mut self) {
        let last = self.systems.run().is_some_and(|r| r.k + 1 >= r.params.stages);
        if last {
            let won = self.with_run(|game, run| {
                run.advance();
                game.run_won(run)
            });
            if let Some(screen) = won {
                self.run_goto(screen);
            }
        } else {
            self.open_upgrades();
        }
    }

    fn hp_fraction(&self) -> f32 {
        self.car.damage.health_fraction() as f32
    }

    fn leaderboard_continue(&mut self) {
        if self.systems.run().is_some_and(|r| r.phase == Phase::Cleared) {
            self.run_after_stage();
        } else {
            self.lost_stage_screen();
        }
    }

    pub(crate) fn run_open_stage(&mut self) {
        let Some((boss, first_traps)) = self.systems.run().map(|r| (r.params.is_boss(r.k), r.params.has_traps(r.k) && r.params.traps_before(r.k) == 0)) else { return };
        if !self.systems.intros || !(boss || first_traps) {
            return self.run_goto(Screen::Roadmap);
        }
        if first_traps {
            let flight = self.trap_flight();
            if flight.is_none() {
                return self.run_goto(Screen::Roadmap);
            }
            self.systems.fly_intro(flight);
            if let Some(eye) = self.intro_view().map(|v| v.transform.origin) {
                self.build_world_round([eye.x as f64, eye.z as f64]);
            }
        }
        self.run_goto(Screen::Intro);
    }

    fn trap_flight(&self) -> Option<super::intro::Flight> {
        let run = self.systems.run()?;
        let (stage, course) = run.stage.as_ref().zip(run.traps.as_ref())?;
        let line = stage.line.iter().map(|p| gdcompat::Vec3::new(p[0], self.ground_height(p[0] as f64, p[1] as f64) as f32, p[1])).collect();
        let samples: Vec<usize> = course.traps.iter().map(|t| t.sample).collect();
        let f = |k: &str| self.config.f64(k) as f32;
        let pace = super::intro::Pace { height_m: f("run_intro_height_m"), slow_mps: f("run_intro_slow_mps"), lead_s: f("run_intro_lead_s"), leg_s: f("run_intro_leg_s"), hold_s: f("run_intro_hold_s") };
        super::intro::Flight::new(line, &samples, pace)
    }

    pub fn intro_view(&self) -> Option<crate::camera::View> {
        let (eye, target) = self.systems.intro()?.eye_and_target();
        Some(crate::camera::View { transform: crate::stage_replay::looking_at(eye, target), fov: self.config.f64("chase_fov") as f32 })
    }

    fn close_intro(&mut self) {
        if self.systems.intro().is_some() {
            self.systems.fly_intro(None);
            let at = self.car.vehicle.transform.origin;
            self.build_world_round([at.x as f64, at.z as f64]);
        }
        self.run_goto(Screen::Roadmap);
    }

    fn tick_intro(&mut self) {
        let Some(flight) = self.systems.intro_mut() else { return };
        let before = flight.showing();
        flight.t += DT as f32;
        let (over, changed) = (flight.over(), flight.showing() != before);
        if over {
            self.close_intro();
        } else if changed {
            self.run_bump();
        }
    }

    fn run_next_stage(&mut self) {
        if !self.run_build_stage() {
            return self.end_stage(StageEnd::NoStage);
        }
        self.run_open_stage();
    }

    fn run_car_half_length(&self, car: &str) -> f32 {
        let row = config::Catalogue::by_id(&self.catalogue.cars, fitting::car_in_model_key(car));
        let length = row.and_then(|r| r.get("body")?.as_list()?.get(2)?.as_f64());
        length.map_or(self.half_length, |l| (l * 0.5) as f32)
    }

    fn behind_ghost(&self, ghost: [f32; 2], dir: [f32; 2], car: &str) -> [f32; 2] {
        let back = self.config.f64("run_start_behind_ghost_cars") as f32 * self.run_car_half_length(car) * 2.0 / dir[0].hypot(dir[1]).max(1e-6);
        [ghost[0] - dir[0] * back, ghost[1] - dir[1] * back]
    }

    fn run_retry(&mut self) {
        let retried = self.with_run(|game, run| {
            let retried = run.retry();
            if retried {
                game.back_to_start(run);
            }
            retried
        });
        if retried == Some(true) {
            self.run_goto(Screen::Stage);
        }
    }

    pub fn can_quit_run(&self) -> bool {
        self.systems.lobby().is_none_or(|l| l.is_host())
    }

    pub fn run_quit(&mut self) {
        if !self.can_quit_run() {
            return;
        }
        if self.systems.lobby().is_some() {
            self.lobby_do(|l| l.over());
        } else {
            self.end_stage(StageEnd::Quit);
        }
    }

    pub fn run_hud(&self) -> Option<(f64, f64, Option<String>)> {
        let r = self.systems.run()?;
        (r.phase == Phase::Driving && self.systems.spectating().is_none()).then(|| (r.delta_s(), r.left_m(), (r.penalty_s > 0.0).then(|| penalty_text(r.penalty_s))))
    }

    pub fn trap_hud(&self) -> Option<TrapPanel> {
        let r = self.systems.run().filter(|r| r.phase == Phase::Driving && self.systems.spectating().is_none())?;
        TrapPanel::of(r, self.config.f64("run_trap_result_s"))
    }

    pub fn dev_win_rally(&mut self, card: &str) {
        let Some(id) = card.strip_prefix("opp:").filter(|id| self.systems.run_screen == Screen::Opponents && self.is_opponent(id)) else { return };
        self.profile.money += Params::from_config(&self.config).rally_pay(self.opponent_pay_mult(id));
        self.win_car(id);
        self.audio.play_shared("won");
        self.run_bump();
    }

    pub fn dev_finish_stage(&mut self) {
        let Some(run) = self.systems.run_mut().filter(|r| r.phase == Phase::Driving) else { return };
        let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) else { return };
        let end = line.len() - 1;
        run.progress = end;
        let (a, b) = (line[end.saturating_sub(HEADING_LOOKAHEAD)], line[end]);
        self.place_car_facing([b[0] as f64, b[1] as f64], [b[0] - a[0], b[1] - a[1]]);
    }

    pub(crate) fn run_reset_to_checkpoint(&mut self) -> bool {
        if !self.run_active() {
            return false;
        }
        let Some(run) = self.systems.run_mut() else { return false };
        let i = run.back_to_checkpoint();
        let Some((ghost, start_dir)) = ghost_start(run) else { return false };
        let (at, dir) = if i == 0 {
            let car = run.car.clone();
            (self.behind_ghost(ghost, start_dir, &car), start_dir)
        } else {
            let Some(line) = run.stage.as_ref().map(|s| &s.line) else { return false };
            let (a, b) = (line[i], line[(i + HEADING_LOOKAHEAD).min(line.len() - 1)]);
            (a, [b[0] - a[0], b[1] - a[1]])
        };
        self.place_car_facing([at[0] as f64, at[1] as f64], dir);
        true
    }

    pub fn run_countdown(&self) -> Option<i64> {
        let r = self.systems.run()?;
        (r.phase == Phase::Countdown).then(|| r.countdown_s.ceil() as i64)
    }

    pub fn run_launching(&self) -> bool {
        self.systems.run().is_some_and(super::Run::launching)
    }

    pub(crate) fn launch_input(&self) -> Option<TickInput> {
        let run = self.systems.run().filter(|r| r.launching())?;
        let (line_up, dir) = ghost_start(run)?;
        let car = &self.car.vehicle;
        let (at, v) = (car.transform.origin, car.linear_velocity);
        let long = dir[0].hypot(dir[1]).max(1e-6);
        let ahead = [dir[0] / long, dir[1] / long];
        let left = (((line_up[0] - at.x) * ahead[0] + (line_up[1] - at.z) * ahead[1]) as f64 - LINE_UP_SHORT_M).max(0.0);
        let speed = (v.x * ahead[0] + v.z * ahead[1]) as f64;
        let waiting = run.countdown_s - run.params.countdown_s > run.launch_s() * (1.0 - ROLL_FROM);
        let wanted = if waiting { 0.0 } else { (2.0 * ROLL_BRAKING * left).sqrt().min(ROLL_TOP_MPS) };
        let pedals = |gas: f64, brake: f64, hand: f64| TickInput::pack(&[gas as f32, brake as f32, 0.0, 0.0, hand as f32, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        Some(if wanted > 0.0 && speed < wanted {
            pedals(((wanted - speed) * ROLL_GAS_GAIN).min(ROLL_GAS_MOST), 0.0, 0.0)
        } else if speed > ROLL_STILL_MPS {
            pedals(0.0, ((speed - wanted) * ROLL_BRAKE_GAIN).min(1.0), 0.0)
        } else {
            pedals(0.0, 0.0, 1.0)
        })
    }

    pub fn wrong_way(&self) -> Option<WrongWay> {
        let z = self.car.vehicle.transform.basis.column(2);
        let wrong = self.systems.run()?.wrong_way([-z.x, -z.z])?;
        let t = self.car.vehicle.transform.origin;
        let surface = self.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(t.x as f64, t.z as f64));
        (surface.road > WRONG_WAY_ROAD_MIN).then_some(wrong)
    }

    pub fn start_clock_text(&self) -> Option<String> {
        match self.systems.run()?.phase {
            Phase::Driving => Some("GO".into()),
            _ => self.run_countdown().filter(|_| !self.run_launching()).map(|n| format!("00:{n:02}")),
        }
    }
}

fn ghost_start(run: &Run) -> Option<([f32; 2], [f32; 2])> {
    let line = &run.stage.as_ref()?.line;
    let (a, b) = (*line.first()?, line[HEADING_LOOKAHEAD.min(line.len() - 1)]);
    Some((run.ghost_line.first().copied().unwrap_or(a), [b[0] - a[0], b[1] - a[1]]))
}

pub fn stage_pay_text(p: &Params, mult: f64) -> String {
    let (first, last) = (p.stage_pay(mult, 0), p.stage_pay(mult, p.stages.saturating_sub(1)));
    if first == last { format!("{} per stage", money(first)) } else { format!("{} to {} per stage", money(first), money(last)) }
}

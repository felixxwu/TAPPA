//! Ties a `Run` to the game: starting it against an opponent, building each stage on the roads, the per-tick clock, pay, the draft and the screens.

use super::stage::{self, Graph};
use super::{Params, Phase, Reason, Run, REPAIR};
use crate::fitting;
use crate::pages::common::{Entry, Row, Strip};
use crate::pages::confirm::{Action, ConfirmSpec};
use crate::pages::ready::{self, Ready};
use crate::pages::roadmap::{Roadmap, Side};
use crate::pages::run::RunPage;
use crate::world_systems::roads::RoadMap;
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
pub mod saved;
pub mod spectate;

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
    Roadmap,
    Ready,
    Stage,
    Finish,
    Replay,
    Cleared,
    Leaderboard,
    Damage,
    Draft,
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
    format!("Cut penalty: +{penalty_s:.2}s")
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

pub fn racing_line_on(g: &Game) -> bool {
    g.profile.get_setting(RACING_LINE_KEY).and_then(Value::as_bool).unwrap_or(true)
}

pub fn racing_line_chevrons(g: &Game) -> Vec<Chevron> {
    let Some(r) = g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving) && racing_line_on(g)) else { return Vec::new() };
    let v = g.car.vehicle.linear_velocity;
    let speed = v.x.hypot(v.z) as f64;
    let ground = |p: [f32; 2]| g.ground_height(p[0] as f64, p[1] as f64) as f32 + LINE_LIFT_M;
    let here = r.shown_here_m();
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
                let limit = r.brake_limit.get(i..i + 2).map_or(f64::MAX, |l| l[0] + (l[1] - l[0]) * f as f64);
                let brake = ((speed - limit) / BRAKE_BLEND_MPS + 0.5).clamp(0.0, 1.0) as f32;
                out.push(Chevron { at: [at[0], y, at[1]], dir: [dir[0] * CHEVRON_SPAN_M, ahead - y, dir[1] * CHEVRON_SPAN_M], brake });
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

pub fn coin_points(g: &Game) -> Vec<[f32; 3]> {
    let Some(r) = g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving)) else { return Vec::new() };
    r.coins.iter().map(|p| [p[0], g.ground_height(p[0] as f64, p[1] as f64) as f32 + COIN_LIFT_M, p[1]]).collect()
}

pub fn ghost_car(g: &Game) -> Option<&str> {
    let r = g.systems.run.as_ref()?;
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

fn on_ground(g: &Game, p: [f32; 2], keys: SurfaceKeys) -> f64 {
    let (x, z) = (p[0] as f64, p[1] as f64);
    let surface = g.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(x, z));
    let c = &g.config;
    let ice = engine_sim::surface::ice_weight(c.f64("deep_snow_depth_m") > 0.0, surface.road, x, z, c.f64("ice_noise_freq_per_m"), c.f64("ice_noise_cutoff"));
    level::lerpf(engine_sim::tire::surface_blend(c.f64(keys.grass), c.f64(keys.gravel), c.f64(keys.tarmac), surface), c.f64(keys.ice), ice)
}

pub(crate) fn road_grip(g: &Game, p: [f32; 2]) -> f32 {
    on_ground(g, p, GRIP) as f32
}

fn weather_mult(cat: &config::Catalogue, c: &config::Config, weather: &str) -> f64 {
    cat.weather.iter().find(|w| w.get("id").and_then(Cv::as_str) == Some(weather)).and_then(|w| w.get("grip_mult")).and_then(Cv::as_str).map_or(1.0, |k| c.f64(k))
}

pub fn ghost_effort(cat: &config::Catalogue, car: &str) -> f64 {
    config::Catalogue::by_id(&cat.cars, car).and_then(|s| s.get("ghost_effort")).and_then(config::Value::as_f64).unwrap_or(1.0)
}

pub fn stock_car(cat: &config::Catalogue, authored: &config::Config, c: &config::Config, id: &str, weather: &str) -> Option<super::target::Car> {
    let f = fitting::field(cat, authored, c, &fitting::record(id, &[]))?;
    let mut car = sim_fielded(c, &f.cfg);
    car.grip *= weather_mult(cat, c, weather);
    Some(car)
}

pub(super) fn nitrous_share(c: &config::Config, cfg: &config::Config) -> f64 {
    if cfg.bool("nitrous_unlimited") { 1.0 } else { (cfg.f64("nitrous_tank_seconds") / c.f64("run_sim_nitrous_full_s")).min(1.0) }
}

pub fn sim_fielded(c: &config::Config, cfg: &config::Config) -> super::target::Car {
    let boosted;
    let cfg = if cfg.f64("nitrous_tank_seconds") > 0.0 {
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
        brake_n: 2.0 * cfg.f64("brake_torque") * (1.0 + cfg.f64("brake_bias_front")) / cfg.f64("wheel_radius"),
        brake_grip: cfg.f64("brake_grip_mult"),
        driven: match cfg.get("drive_mode").and_then(Cv::as_i64) {
            _ if awd => 1.0,
            Some(2) => cfg.f64("weight_front") - WEIGHT_TRANSFER,
            _ => 1.0 - cfg.f64("weight_front") + WEIGHT_TRANSFER,
        }
        .clamp(0.3, 1.0),
        top_mps: fitting::top_speed_mps(cfg) * cfg.f64("gearing_headroom"),
        roll: cfg.f64("rolling_resistance"),
        pull: pull_table(c, cfg),
        shift_s: cfg.f64("shift_time"),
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
    if let Some(pose) = g.systems.spectate.as_ref().and_then(|_| g.spectate_pose()) {
        let r = g.systems.run.as_ref().filter(|r| pose.stage == r.k)?;
        return ghost_motion_at(g, r, pose.t);
    }
    let r = g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving))?;
    ghost_motion_at(g, r, r.elapsed_s)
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
        max_drift: physics::car::peak_grip_angle(on_ground(g, here, SLIP_PEAK)) as f32,
    };
    Some((t, motion))
}

pub fn ghost_tune(g: &Game) -> super::ghost::Tune {
    let f = |k: &str| g.config.f64(k) as f32;
    super::ghost::Tune { spring_hz: f("run_ghost_spring_hz"), damping: f("run_ghost_damping"), roll_per_g: f("run_ghost_roll_deg_per_g").to_radians(), pitch_per_g: f("run_ghost_pitch_deg_per_g").to_radians() }
}

impl Game {
    pub(crate) fn level_max(&self) -> i64 {
        self.config.f64("run_level_max") as i64
    }

    pub fn part_change(&self, id: &str, before: &Value, after: &Value) -> String {
        let line = fitting::change_line(&self.catalogue, &self.authored, &self.config, before, after);
        if line.is_empty() { fitting::part_label(&self.catalogue, id).1 } else { line }
    }

    fn ready_sheet(&self, run: &Run) -> Ready {
        let (cat, owned, start) = (&self.catalogue, &self.profile.owned, self.run_record(&run.car));
        let fitted = self.fitted_parts(&run.car);
        let slots = (0..self.part_slots()).map(|i| fitted.get(i).map(|p| ready::Part { icon: fitting::part_icon(cat, p), name: fitting::shop_label(cat, p).0 })).collect();
        let upgrades = run
            .taken
            .iter()
            .map(|(id, _)| (id, run.level(id)))
            .filter(|(id, level)| *level > fitting::level_on(&start, id).unwrap_or(1))
            .map(|(id, level)| {
                let before = fitting::with_part_from(owned, &start, id);
                ready::Upgrade { icon: fitting::part_icon(cat, id), name: fitting::part_label(cat, id).0, level, top: fitting::max_level(cat, id, run.params.level_max), change: self.part_change(id, &before, owned) }
            })
            .collect();
        Ready { stage: run.k + 1, stages: run.params.stages, slots, upgrades }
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
        self.systems.run.as_ref().is_some_and(|r| matches!(r.phase, Phase::Countdown | Phase::Driving))
    }

    pub fn run_driving(&self) -> bool {
        self.systems.run_screen == Screen::Stage && self.systems.run.as_ref().is_some_and(|r| r.phase == Phase::Driving)
    }

    pub fn run_finishing(&self) -> bool {
        matches!(self.systems.run_screen, Screen::Finish | Screen::Waiting)
    }

    pub(crate) fn run_held(&self) -> bool {
        self.systems.run.as_ref().is_some_and(|r| r.phase == Phase::Countdown)
    }

    pub fn car_price(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("price")).and_then(Cv::as_i64).unwrap_or(0)
    }

    fn is_starter(&self, id: &str) -> bool {
        self.authored.get("level_car_id").and_then(Cv::as_str) == Some(id)
    }

    pub fn opponents(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.catalogue_ids().into_iter().filter(|id| !self.is_starter(id)).collect();
        ids.sort_by_key(|id| (self.perf_of(&fitting::record(id, &[])), self.car_price(id)));
        ids
    }

    pub fn entry_band(&self, id: &str) -> (i64, i64) {
        let score = self.perf_of(&fitting::record(id, &[])).unwrap_or(super::perf::MIN_SCORE);
        let (below, above) = (self.config.f64("run_entry_below").round() as i64, self.config.f64("run_entry_above").round() as i64);
        let (lo, hi) = (score - below, score + above);
        ((lo.div_euclid(10) * 10).max(super::perf::MIN_SCORE), ((hi + 9).div_euclid(10) * 10).min(super::perf::MAX_SCORE))
    }

    pub fn opponent_open(&self, id: &str) -> bool {
        self.is_opponent(id) && self.owned_ids().iter().any(|car| self.in_entry_band(car, id))
    }

    fn is_opponent(&self, id: &str) -> bool {
        self.catalogue_ids().iter().any(|o| o == id) && !self.is_starter(id)
    }

    fn in_entry_band(&self, car: &str, opponent: &str) -> bool {
        let (lo, hi) = self.entry_band(opponent);
        self.perf_of_car(car).is_some_and(|p| (lo..=hi).contains(&p))
    }

    pub fn can_enter(&self, car: &str, opponent: &str) -> bool {
        self.owns(car) && self.is_opponent(opponent) && (self.systems.lobby.is_some() || self.in_entry_band(car, opponent))
    }

    pub fn owns(&self, id: &str) -> bool {
        self.profile.owns(id)
    }

    pub(crate) fn car_name(&self, id: &str) -> String {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("name")).and_then(Cv::as_str).unwrap_or(id).to_string()
    }

    pub(crate) fn owned_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.profile.models().map(String::from).collect();
        ids.sort_by_key(|id| self.car_price(id));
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
        let was_run = self.systems.run.take().is_some();
        self.clear_tapes();
        self.systems.forced_weather.clear();
        self.systems.run_screen = Screen::Main;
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
        self.systems.wrecked = false;
        self.car.drivetrain.engine.killed = false;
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
        params.rally = self.opponents().iter().position(|o| o == opponent).unwrap_or(0);
        self.systems.run_confirm = None;
        self.systems.repair_confirm = false;
        fitting::switch_to(self, id);
        fitting::drive(self, self.run_record(id));
        self.respawn_mend();
        let mut run = Run::new(id, opponent, self.price_scale(opponent), self.run_seed(), params);
        run.taken = fitting::starting_taken(&self.catalogue, &self.profile.owned);
        self.systems.run = Some(run);
        if !self.run_build_stage() {
            self.systems.run = None;
            self.run_restore_car();
            return false;
        }
        self.stat(|s| s.runs += 1);
        self.systems.run_screen = Screen::Roadmap;
        self.run_bump();
        true
    }

    pub(crate) fn run_strip_parts(&mut self) {
        self.profile.owned["parts"] = json!([]);
        fitting::apply(self);
    }

    fn run_build_stage(&mut self) -> bool {
        let Some(mut run) = self.systems.run.take() else { return false };
        let ok = self.run_place_stage(&mut run);
        self.systems.run = Some(run);
        ok
    }

    pub(crate) fn road_map(&self) -> Option<Arc<RoadMap>> {
        let roads = &self.streamer.as_ref()?.terrain.bake.roads;
        Some(self.systems.road_map.get_or_init(|| Arc::new(RoadMap::of(roads))).clone())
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
        let (mut found, mut fallback) = (None, None);
        let spent = std::mem::take(&mut run.spent);
        let mut rng = run.stage_rng();
        for _ in 0..START_TRIES {
            let from = rng.below(pos.len());
            if let Some(st) = stage::build(&g, from, None, target + models::start_lines::LEN as f32, clear, tail, &spent, &mut rng).and_then(|st| stage::start_on_straight(&g, st)) {
                if run.params.rally != 0 || stage::mostly_downhill(&g, &st.ids) {
                    found = Some(st);
                    break;
                }
                fallback.get_or_insert(st);
            }
        }
        run.spent = spent;
        let Some(stage) = found.or(fallback) else {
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
        let Some(mut car) = stock_car(&self.catalogue, &self.authored, &self.config, &run.opponent, weather) else { return false };
        let effort = run.params.effort(run.k) * ghost_effort(&self.catalogue, &run.opponent);
        car.ease(effort);
        let c = &self.config;
        let line = super::target::Line { margin_m: c.f64("run_line_margin_m") as f32, iters: c.f64("run_line_iters") as usize, shortness: c.f64("run_line_shortness") as f32 };
        let widths = stage::widths(&roads.sw, &stage.ids);
        let raced: Vec<[f32; 2]> = std::iter::once(start).chain(super::target::racing_line(&stage.line, &widths, line)).collect();
        run.shown_line = super::target::racing_line(&stage.line, &widths, super::target::Line { margin_m: c.f64("run_draw_line_margin_m") as f32, ..line });
        let grip: Vec<f32> = raced.iter().map(|&p| road_grip(self, p)).collect();
        let raced_h: Vec<f32> = h.first().copied().into_iter().chain(h.iter().copied()).collect();
        let pace = super::target::times(&raced, &raced_h, &grip, &car);
        run.brake_limit = self.braking_points(&run.shown_line, &h, weather);
        run.ghost_line = raced;
        run.ghost_grip = car.grip;
        self.set_tapes(&stage);
        self.stand_at_start(run, start, dir);
        self.car.damage.hp = self.car.damage.hp.max(LIMPING_HP);
        self.systems.forced_weather = run.params.weather_for(run.k).to_string();
        let coins = super::target::bend_coins(&stage.line, &widths, &run.ghost_line[1..], self.config.f64("run_coin_bend_radius_m"), run.params.coin_gap_m as f32, self.config.f64("run_coin_edge_m") as f32, self.config.f64("run_coin_line_clear_m") as f32);
        run.begin_stage(stage, pace);
        run.set_coins(coins);
        true
    }

    fn braking_points(&self, line: &[[f32; 2]], height: &[f32], weather: &str) -> Vec<f64> {
        let mut own = sim_fielded(&self.config, &self.fitted);
        own.grip *= weather_mult(&self.catalogue, &self.config, weather) * self.config.f64("run_draw_brake_grip");
        let grip: Vec<f32> = line.iter().map(|&p| road_grip(self, p)).collect();
        super::target::limits(line, height, &grip, &own)
    }

    pub(crate) fn run_retuned(&mut self) {
        let (Some(run), Some(s)) = (&self.systems.run, &self.streamer) else { return };
        let Some(stage) = &run.stage else { return };
        let height: Vec<f32> = stage.line.iter().map(|p| s.terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
        let limit = self.braking_points(&run.shown_line, &height, run.params.weather_for(run.k));
        if let Some(run) = &mut self.systems.run {
            run.brake_limit = limit;
        }
    }

    fn set_tapes(&mut self, stage: &stage::Stage) {
        let c = &self.config;
        let tapes = stage::tapes(&stage.exits, c.f64("run_tape_offset_m") as f32, c.f64("run_tape_half_m") as f32, c.f64("run_tape_crowd_behind_m") as f32);
        let r = c.f64("run_tape_half_m") * CROWD_SPREAD;
        let mut groups = self.show_lines(&self.stage_lines(stage));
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
        self.car.damage.engine_temp = 0.0;
        self.course_afresh();
        self.systems.tape = Default::default();
        self.systems.stunt_base = self.systems.stunts.earned;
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
        [at(0, far(Box::new(0..n), 0).unwrap_or(n - 1), "start"), at(n - 1, far(Box::new((0..n).rev()), n - 1).unwrap_or(0), "finish")].into_iter().flatten().collect()
    }

    fn clear_tapes(&mut self) {
        self.systems.run_tapes.clear();
        self.show_rally();
    }

    pub fn run_pool(&self, run: &Run) -> Vec<String> {
        let awd = fitting::kit_mode(fitting::AWD_KIT) == Some(fitting::stock_mode(&self.catalogue, &run.car)) || self.fitted_parts(&run.car).iter().any(|p| p == fitting::AWD_KIT);
        let kit = (!awd).then(|| fitting::AWD_KIT.to_string());
        fitting::systems(&self.catalogue).into_iter().chain(kit).filter(|k| run.level(k) < fitting::max_level(&self.catalogue, k, run.params.level_max)).collect()
    }

    fn upgrades_to_offer(&self, run: &Run) -> usize {
        if run.phase == Phase::Draft {
            return run.offer.iter().filter(|k| *k != REPAIR).count();
        }
        let pool = self.run_pool(run);
        match self.systems.lobby.as_ref().and_then(|l| l.draft_cards(run.k)) {
            Some(cards) => run.shared_draft(&cards, &pool).len(),
            None => pool.len().min(run.params.cards),
        }
    }

    pub(crate) fn tick_run(&mut self) {
        if matches!(self.systems.run_screen, Screen::Roadmap | Screen::Ready) {
            return;
        }
        let Some(mut run) = self.systems.run.take() else { return };
        let wrecked = self.driverless();
        let t = self.car.vehicle.transform.origin;
        let had = run.coins_got;
        let changed = run.tick(DT, [t.x, t.z], wrecked, || self.settle_stunts());
        if run.coins_got > had {
            let n = run.coins_got - had;
            self.stat(|s| s.add("coins", n as f64));
            let text = if n > 1 { format!("Coins x{n} +{}", money(n * run.coin_value())) } else { format!("Coin +{}", money(run.coin_value())) };
            self.systems.stunts.say(text, self.config.f64("stunt_message_s"));
            self.audio.play_beep(self.config.f64("stunt_sfx_freq_hz"), self.config.f64("stunt_sfx_duration_s"), 0.0);
        }
        if changed {
            if run.phase == Phase::Cleared {
                self.end_wreck();
            }
            self.run_phase_changed(&mut run);
        }
        self.systems.run = Some(run);
    }

    fn run_phase_changed(&mut self, run: &mut Run) {
        if self.lobby_report(run) {
            return;
        }
        self.run_settle(run);
    }

    pub(crate) fn run_settle(&mut self, run: &mut Run) {
        match run.phase {
            Phase::Cleared => {
                let mut history = self.systems.tape.hp_timeline();
                let end = self.hp_fraction();
                if history.last().is_none_or(|last| (last - end).abs() > 1e-4) {
                    history.push(end);
                }
                run.hp_history = history;
                if let Some(time) = run.finish_s() {
                    self.stat(|s| s.best("best_margin_s", run.target_s - time));
                }
                self.profile.money += run.pay.stage + run.pay.fast + run.pay.coins;
                self.systems.run_screen = Screen::Finish;
                self.run_bump();
            }
            Phase::Over(_) if run.can_retry() => {
                self.systems.run_screen = Screen::Failed;
                self.run_bump();
            }
            Phase::Over(_) => {
                self.run_finish_stats(run, false);
                self.systems.run_screen = Screen::Over;
                self.run_bump();
            }
            _ => {}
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
    }

    pub fn run_page(&self) -> Option<RunPage> {
        let owned = self.owned_ids();
        let mut page = RunPage { id: format!("{:?}", self.systems.run_screen), ..Default::default() };
        match self.systems.run_screen {
            Screen::Stage => return None,
            Screen::Roam | Screen::RoamCars | Screen::RoamParts => {
                self.roam_page(&mut page)?;
            }
            Screen::Multiplayer | Screen::JoinCode => return self.mp_page(self.systems.run_screen),
            Screen::Invite | Screen::WaitStart | Screen::Waiting | Screen::Leaderboard => return self.lobby_page(self.systems.run_screen),
            Screen::Main => {
                page.title = "TAPPA".into();
                page.entries = vec![
                    Entry::new("start", "Race").icon("race").desc("Pick an opponent, win their car"),
                    Entry::new("garage", "Garage").icon("garage").desc("Buy and fit parts"),
                ];
                if self.systems.can_multiplayer {
                    page.entries.push(Entry::new("mp", "Multiplayer").icon("multiplayer").desc("Race a rally with friends"));
                }
                page.entries.extend([
                    Entry::new("roam", "Free roam").icon("roam").desc("Drive anywhere in any car with any upgrade"),
                    Entry::new("stats", "Stats").icon("stats"),
                    Entry::new("settings", "Settings").icon("settings"),
                ]);
                if self.systems.can_quit {
                    page.entries.push(Entry::new("quit_game", "Quit game").icon("quit"));
                }
                if self.level.as_ref().is_some_and(|l| l.stale_bake) {
                    page.header = vec![LEVEL_STALE_NOTICE.into()];
                    page.header_roles = vec![Role::Red];
                }
            }
            Screen::Opponents => {
                let params = Params::from_config(&self.config);
                page.title = "Pick a rally".into();
                page.header = vec![format!("Beat all {} stages to win their car", params.stages)];
                page.entries = self
                    .opponents()
                    .iter()
                    .enumerate()
                    .map(|(n, id)| {
                        let (lo, hi) = self.entry_band(id);
                        let mut e = Entry::new(&format!("opp:{id}"), &format!("Rally {}", n + 1)).desc(&format!("Opponent: {}", self.car_name(id)));
                        e.extra = format!("Entry {lo}-{hi}");
                        e.greyed = !self.opponent_open(id);
                        e.role = Some(if e.greyed { Role::Muted } else { Role::Green });
                        if e.greyed {
                            e.note = "No car of yours in this range".into();
                            e.icon = "lock".into();
                        } else {
                            e.car = id.clone();
                        }
                        e
                    })
                    .collect();
                let rallies = self.opponents();
                let next = rallies.iter().position(|id| self.opponent_open(id) && !owned.contains(id)).or_else(|| rallies.iter().rposition(|id| self.opponent_open(id)));
                page.selected = rallies.iter().position(|id| *id == self.systems.run_opponent).or(next).unwrap_or(0);
                page.back_key = Some("back".into());
            }
            Screen::Resume => self.resume_page(&mut page),
            Screen::Cars => {
                page.title = format!("vs {}: pick your car", self.car_name(&self.systems.run_opponent));
                page.header = vec!["Your cars with the parts fitted".into()];
                let (lo, hi) = self.entry_band(&self.systems.run_opponent);
                page.entries = owned
                    .iter()
                    .map(|id| {
                        let mut e = Entry::new(&format!("car:{id}"), &self.car_name(id)).car(&self.garage_model(id)).desc(&self.car_figures(id)).perf(&self.perf_text(id)).extra(&self.slots_text(id), true);
                        if !self.can_enter(id, &self.systems.run_opponent) {
                            e.greyed = true;
                            e.note = format!("Entry is PI {lo}-{hi}");
                        }
                        e
                    })
                    .collect();
                page.selected = owned.iter().position(|id| *id == self.systems.parts_car).unwrap_or(0);
                page.actions = vec![Entry::new(FIT_PARTS, "Fit parts")];
                page.back_key = Some("back".into());
            }
            Screen::Garage => {
                page.title = "Garage".into();
                page.header = vec![money(self.profile.money)];
                page.header_roles = vec![Role::Money];
                page.entries = owned.iter().map(|id| Entry::new(&format!("car:{id}"), &self.car_name(id)).car(&self.garage_model(id)).desc(&self.slots_text(id)).perf(&self.perf_text(id))).collect();
                let left = self.catalogue.cars.len().saturating_sub(owned.len());
                if left > 0 {
                    page.entries.push(Entry::new("", &format!("{left} to win")).icon("trophy").desc("Race opponents to win cars").greyed());
                }
                page.selected = owned.iter().position(|id| *id == self.systems.parts_car).unwrap_or(0);
                page.back_key = Some("back".into());
            }
            Screen::Parts => self.parts_page(&mut page),
            Screen::Engines => self.engines_page(&mut page),
            Screen::Stats => {
                let s = self.run_stats_live();
                page.title = "Stats".into();
                let n = |k: &str| ui::number::grouped(s.get(k).round() as i64);
                let metres = |m: f64| if m >= 1000.0 { format!("{:.1} km", m / 1000.0) } else { format!("{} m", m.round() as i64) };
                let secs = |t: f64| format!("{t:.1} s");
                let row = |name: &str, v: String, role: Role, section: &str| Entry::new("", name).value(&v, role).section(section);
                let ink = |name: &str, v: String, section: &str| row(name, v, Role::Ink, section);
                let cash = |name: &str, v: i64, section: &str| row(name, money(v), Role::Money, section);
                page.list = true;
                page.entries = vec![
                    ink("Rallies started", s.runs.to_string(), "Racing"),
                    ink("Rallies won", s.wins.to_string(), "Racing"),
                    ink("Stages cleared", s.stages.to_string(), "Racing"),
                    ink("Best run", format!("{} {}", s.best_stage, if s.best_stage == 1 { "stage" } else { "stages" }), "Racing"),
                    ink("Biggest margin over the ghost", secs(s.get("best_margin_s")), "Racing"),
                    ink("Cars won", format!("{} of {}", owned.len(), self.catalogue.cars.len()), "Racing"),
                    ink("Coins collected", n("coins"), "Racing"),
                    ink("Distance driven", metres(s.get("distance_m")), "Driving"),
                    ink("Top speed", format!("{} mph", (s.get("top_speed_mps") / 0.44704).round() as i64), "Driving"),
                    ink("Crashes", n("crashes"), "Driving"),
                    ink("Wrecks", n("wrecks"), "Driving"),
                    ink("Drifts", n("drifts"), "Drifting"),
                    ink("Longest drift", format!("{}, {}", metres(s.get("drift_best_m")), secs(s.get("drift_best_s"))), "Drifting"),
                    ink("Total drift distance", metres(s.get("drift_total_m")), "Drifting"),
                    cash("Best drift", s.get("drift_best_pay") as i64, "Drifting"),
                    ink("Jumps", n("jumps"), "Jumping"),
                    ink("Longest jump", format!("{}, {}", metres(s.get("jump_best_m")), secs(s.get("jump_best_s"))), "Jumping"),
                    ink("Total jump distance", metres(s.get("jump_total_m")), "Jumping"),
                    cash("Best jump", s.get("jump_best_pay") as i64, "Jumping"),
                    ink("Near misses", n("near_misses"), "Other stunts"),
                    ink("Reverse entries", n("reverse_entries"), "Other stunts"),
                    ink("Speed runs", n("speed_runs"), "Other stunts"),
                    ink("Spectator bowling", n("bowling"), "Other stunts"),
                    cash("Earned from stunts", s.get("stunt_money") as i64, "Money"),
                    cash("Earned from rallies", s.earned, "Money"),
                ];
                for e in &mut page.entries {
                    e.row = Row::Press;
                }
                page.footer = vec![Entry::new("back", "Back")];
                page.back_key = Some("back".into());
            }
            Screen::Roadmap => {
                let run = self.systems.run.as_ref()?;
                page.roadmap = Some(Roadmap {
                    stages: run.params.stages,
                    done: run.k,
                    retries: run.retries_left,
                    you: Side { car: fitting::drawn_car(self), name: self.car_name(&run.car), perf: self.perf_of(&self.profile.owned).map_or(String::new(), |p| format!("PI {p}")) },
                    opponent: Side { car: run.opponent.clone(), name: self.car_name(&run.opponent), perf: self.perf_of_opponent(&run.opponent, run.k).map_or(String::new(), |p| format!("PI {p}")) },
                    target: time_text(run.target_s),
                    length_m: run.stage.as_ref().map_or(0.0, |s| s.length_m),
                    weather: run.params.weather_for(run.k).into(),
                    pay: run.params.stage_pay(run.pay_mult, run.k),
                    route: run.stage.as_ref().map_or(vec![], |s| s.line.iter().map(|p| [p[0] as f32, p[1] as f32]).collect()),
                });
                page.entries = vec![Entry::new("go", "Continue").icon("resume_run")];
                if self.can_quit_run() {
                    page.entries.push(Entry::new("quit", "Quit run"));
                }
            }
            Screen::Ready => {
                let run = self.systems.run.as_ref()?;
                page.ready = Some(self.ready_sheet(run));
                page.entries = vec![Entry::new("go", &format!("Start stage {}", run.k + 1)), Entry::new(crate::pages::ready::TUNE, "Tune car")];
            }
            Screen::Finish => {
                let run = self.systems.run.as_ref()?;
                page.finish = Some(crate::pages::finish::Finish { stage: run.k + 1, time_s: run.finish_s(), opponent: self.car_name(&run.opponent), target_s: run.target_s, penalty_s: run.penalty_s, stopped: run.stopped_by.map(|why| why.text().to_string()) });
                page.replay = true;
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Replay => {
                page.replay = true;
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Damage => {
                let run = self.systems.run.as_ref()?;
                let grading = crate::pages::damage::Grading::from_config(&self.config);
                page.damage = Some(crate::pages::damage::DamageReport::new(run.k + 1, run.hp_history.clone(), &self.car.damage, &grading));
                page.strip = Some(strip(run, run.k + 1, None));
                page.entries = damage_choices(run, &self.car.damage, self.upgrades_to_offer(run));
                page.selected = 1;
                if self.systems.repair_confirm {
                    page.confirm = Some(ConfirmSpec { title: "Repair?".into(), body: "Repairing skips your upgrade for this stage.".into(), stats: Vec::new(), actions: vec![Action::new("Cancel", "run:cancel"), Action::new("Repair", "damage:repair")], default_index: 0, back_index: 0 });
                }
            }
            Screen::Cleared => {
                let run = self.systems.run.as_ref()?;
                page.results = Some(crate::pages::results::Results {
                    stage: run.k + 1,
                    stages: run.params.stages,
                    time_s: run.finish_s(),
                    penalty_s: run.penalty_s,
                    target_s: run.target_s,
                    lines: vec![("Stage pay", run.pay.stage), ("Speed bonus", run.pay.fast), ("Coins", run.pay.coins), ("Stunts", run.pay.stunts)],
                    purse: self.profile.money,
                });
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Draft => {
                let run = self.systems.run.as_ref()?;
                page.title = "Pick one".into();
                page.strip = Some(strip(run, run.k + 1, None));
                page.header = vec!["Levels last for this run".into()];
                page.back_key = Some("back".into());
                page.entries = run
                    .offer
                    .iter()
                    .filter(|k| *k != REPAIR)
                    .map(|k| {
                        let (label, _) = fitting::part_label(&self.catalogue, k);
                        let (at, owned) = (run.level(k), &self.profile.owned);
                        let after = fitting::with_part(owned, k, at + 1);
                        let delta = match (self.perf_of(owned), self.perf_of(&after)) {
                            (Some(a), Some(b)) => format!(" ({:+} PI)", b - a),
                            _ => String::new(),
                        };
                        let mut e = Entry::new(k, &label).icon(&fitting::part_icon(&self.catalogue, k)).desc(&format!("{}{delta}", self.part_change(k, owned, &after)));
                        let top = fitting::max_level(&self.catalogue, k, run.params.level_max);
                        e.extra = format!("Level {at} -> {}", if at + 1 >= top { "Max".to_string() } else { (at + 1).to_string() });
                        e.role = Some(Role::Accent);
                        let too: Vec<String> = self.fitted_parts(&run.car).iter().filter(|p| fitting::follows(&self.catalogue, p) == Some(k.as_str())).map(|p| fitting::part_label(&self.catalogue, p).0).collect();
                        if !too.is_empty() {
                            e.subtitle = format!("{} too", too.join(", "));
                        }
                        e
                    })
                    .collect();
                if self.systems.lobby.is_none() {
                    page.actions = vec![Entry::new("save_quit", "Save & quit")];
                }
                if let Some(k) = &self.systems.run_confirm {
                    let (label, _) = fitting::part_label(&self.catalogue, k);
                    let owned = &self.profile.owned;
                    let stats = super::compare::sheet(self, owned, &fitting::with_part(owned, k, run.level(k) + 1));
                    let mut actions = vec![Action::new("Cancel", "run:cancel"), Action::new(&format!("Take {label}"), "run:take")];
                    let mut body = String::new();
                    if self.car.damage.cooling_broken {
                        actions.insert(1, Action::new("Repair", "run:repair"));
                        body = "Radiator damaged: without a repair the engine may overheat before the end of the next stage.".into();
                    }
                    page.confirm = Some(ConfirmSpec { title: format!("Take {}?", fitting::mid_sentence(&label)), body, stats, actions, default_index: 1, back_index: 0 });
                }
            }
            Screen::Failed => {
                let run = self.systems.run.as_ref()?;
                page.list = true;
                page.title = format!("Stage {} failed", run.k + 1);
                page.strip = Some(strip(run, run.k, Some(run.k)));
                let mut header = vec![match run.phase {
                    Phase::Over(Reason::Wrecked) => "Wrecked".to_string(),
                    Phase::Over(Reason::OutOfTime) => format!("Out of time: the stage ends {} s after the first finish", super::lobby::WAIT_S),
                    _ => format!("Too slow: {}   Target {}", time_text(run.total_s()), time_text(run.target_s)),
                }];
                if run.lost_to_penalty() {
                    header.push(format!("You beat the target on the clock, but the {:.2} s cut penalty lost the stage", run.penalty_s));
                } else if run.phase == Phase::Over(Reason::TooSlow) && run.penalty_s > 0.0 {
                    header.push(format!("Includes a {:.2} s cut penalty", run.penalty_s));
                }
                header.push(format!("Free retries left {} of {}", run.retries_left, run.params.retries));
                page.header = header;
                page.header_roles = vec![Role::Red];
                let retry = Entry::new("retry", "Retry stage").desc("Drive this stage again, the car fully repaired").value(&format!("{} left", run.retries_left), Role::Gold);
                page.entries = vec![retry, Entry::new("give_up", "Give up").desc("End the run here")];
            }
            Screen::Over | Screen::Victory => {
                let run = self.systems.run.as_ref()?;
                let won = self.systems.run_screen == Screen::Victory;
                let why = match run.phase {
                    Phase::Over(Reason::TooSlow) if run.lost_to_penalty() => "Too slow after the cut penalty".to_string(),
                    Phase::Over(reason) => reason.text().to_string(),
                    _ => format!("You beat the {}", self.car_name(&run.opponent)),
                };
                let totals = [("Stages cleared", format!("{} of {}", run.k + won as usize, run.params.stages), Role::Ink), ("Earned", money(run.earned), Role::Money), ("Money", money(self.profile.money), Role::Money)];
                if let Some(id) = self.systems.run_gift.as_ref().filter(|_| won) {
                    let lines = totals.into_iter().map(|(label, value, role)| (label.to_string(), value, ui::theme::role_color(role))).collect();
                    page.gift = Some(crate::pages::gift::Gift { car: id.clone(), name: self.car_name(id), beat: why, lines });
                    page.entries = vec![Entry::new("garage", "Garage"), Entry::new("menu", "Main menu")];
                    return Some(page);
                }
                page.list = true;
                page.title = if won { "Victory".into() } else { "Run over".into() };
                page.header = vec![why];
                page.header_roles = vec![if won { Role::Green } else { Role::Red }];
                page.entries = totals.into_iter().map(|(label, value, role)| Entry::new("", label).value(&value, role).kind(Row::Info)).collect();
                page.footer = vec![Entry::new("menu", "Main menu")];
            }
        }
        self.lobby_dress(&mut page);
        Some(page)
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
            (Screen::Main, "start") if self.systems.lobby.is_none() && self.saved_run().is_some() => self.run_goto(Screen::Resume),
            (Screen::Main, "start") => {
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
            (Screen::Draft, "save_quit") => self.run_save_quit(),
            (Screen::Main, "garage") => {
                self.systems.parts_car.clear();
                self.run_goto(Screen::Garage);
            }
            (Screen::Main, "stats") => self.run_goto(Screen::Stats),
            (Screen::Main, "quit_game") => self.systems.quit = self.systems.can_quit,
            (Screen::Opponents | Screen::Garage | Screen::Stats, "back") => self.run_goto(Screen::Main),
            (Screen::Cars, "back") => self.run_goto(Screen::Opponents),
            (Screen::Parts, "back") if self.systems.part_confirm.is_none() => {
                if !self.close_part_group() {
                    self.run_goto(self.systems.parts_from);
                }
            }
            (Screen::Opponents, k) => {
                if let Some(id) = k.strip_prefix("opp:").filter(|id| self.opponent_open(id)) {
                    self.systems.run_opponent = id.to_string();
                    self.systems.parts_car = self.owned_ids().into_iter().rfind(|car| self.can_enter(car, id)).unwrap_or_default();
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
            (Screen::Engines, "back") => self.run_goto(Screen::Parts),
            (Screen::Engines, k) => {
                if let Some(donor) = k.strip_prefix(ENGINE_KEY) {
                    let car = self.systems.parts_car.clone();
                    self.fit_engine(&car, donor);
                    self.run_goto(Screen::Parts);
                }
            }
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
            (Screen::Cleared, "continue") if self.systems.lobby.is_some() => self.run_goto(Screen::Leaderboard),
            (Screen::Cleared, "continue") => self.run_after_stage(),
            (Screen::Leaderboard, "continue") => self.leaderboard_continue(),
            (Screen::Damage, "damage:upgrade") => self.run_continue(),
            (Screen::Damage, "damage:repair") => {
                if !self.systems.repair_confirm && self.hp_fraction() > 0.5 {
                    self.systems.repair_confirm = true;
                    self.run_bump();
                } else {
                    self.systems.repair_confirm = false;
                    self.run_damage_repair();
                }
            }
            (Screen::Damage, "run:cancel") => {
                self.systems.repair_confirm = false;
                self.run_bump();
            }
            (Screen::Draft, "back") if self.systems.run_confirm.is_none() => self.run_goto(Screen::Damage),
            (Screen::Draft, "run:repair") => {
                self.systems.run_confirm = None;
                self.run_damage_repair();
            }
            (Screen::Draft, "run:take") => {
                if let Some(k) = self.systems.run_confirm.take() {
                    self.run_pick(&k);
                }
            }
            (Screen::Draft, "run:cancel") => {
                self.systems.run_confirm = None;
                self.run_bump();
            }
            (Screen::Draft, k) if k != REPAIR && self.systems.run.as_ref().is_some_and(|r| r.offer.iter().any(|o| o == k)) => {
                self.systems.run_confirm = Some(k.to_string());
                self.run_bump();
            }
            (Screen::Draft, k) => self.run_pick(k),
            (Screen::Failed, "retry") => self.run_retry(),
            (Screen::Stage, RESTART_STAGE) if self.systems.lobby.is_none() => self.run_again(Run::restart_stage),
            (Screen::Failed, "give_up") => self.run_give_up(),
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

    fn open_parts(&mut self, car: &str, from: Screen) {
        if !self.owns(car) {
            return;
        }
        self.systems.parts_car = car.to_string();
        self.systems.parts_from = from;
        self.reset_part_group();
        self.systems.part_confirm = None;
        self.run_goto(Screen::Parts);
    }

    fn parts_key(&mut self, key: &str) {
        let car = self.systems.parts_car.clone();
        if let Some(part) = key.strip_prefix("part:") {
            self.systems.part_cursor = key.to_string();
            let bought = self.bought_parts(&car).iter().any(|b| b == part);
            if bought && part == fitting::SWAP {
                self.open_engines();
            } else if bought {
                self.toggle_part(&car, part);
            } else if part == fitting::SWAP && self.swap_donors(&car).is_empty() {
                return;
            } else if self.profile.money >= self.part_price(&car, part) {
                self.systems.part_confirm = Some(part.to_string());
            }
        } else if let Some(name) = key.strip_prefix(GROUP_KEY) {
            self.systems.part_group = Some(name.to_string());
        } else if key == "run:buy" {
            if let Some(part) = self.systems.part_confirm.take() {
                if self.buy_part(&car, &part) && part == fitting::SWAP {
                    self.open_engines();
                }
            }
        } else if key == "run:cancel" || key == "back" {
            self.systems.part_confirm = None;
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
        if self.has_free_slot(&self.systems.parts_car, fitting::SWAP) {
            self.run_goto(Screen::Engines);
        }
    }

    fn engines_page(&self, page: &mut RunPage) {
        let car = &self.systems.parts_car;
        let now = self.run_record(car);
        let fitted = fitting::swap_donor(&now).unwrap_or(car).to_string();
        let cars: Vec<String> = std::iter::once(car.clone()).chain(self.swap_donors(car)).collect();
        page.title = format!("{} engine", self.car_name(car));
        page.header = vec!["Engines from your cars, which keep theirs".into()];
        page.selected = cars.iter().position(|id| *id == fitted).unwrap_or(0);
        page.entries = cars
            .iter()
            .map(|id| {
                let after = if id == car { fitting::without_part(&now, &fitting::swap_part(&fitted)) } else { fitting::with_part(&now, &fitting::swap_part(id), 1) };
                let title = if id == car { "Own engine".into() } else { self.car_name(id) };
                let mut e = Entry::new(&format!("{ENGINE_KEY}{id}"), &title).car(&self.garage_model(id)).sub(&fitting::engine_text(&self.catalogue, id));
                e.perf = self.perf_of(&after).map_or(String::new(), |p| format!("PI {p}"));
                if *id == fitted {
                    e.value("Fitted", Role::Green)
                } else {
                    e.desc(&fitting::change_line(&self.catalogue, &self.authored, &self.config, &now, &after))
                }
            })
            .collect();
        page.back_key = Some("back".into());
    }

    fn parts_page(&self, page: &mut RunPage) {
        let car = &self.systems.parts_car;
        let (bought, fitted) = (self.bought_parts(car), self.fitted_parts(car));
        page.list = true;
        page.slots = (0..self.part_slots())
            .map(|i| match fitted.get(i) {
                Some(p) => Entry::new("", &fitting::shop_label(&self.catalogue, p).0).icon(&fitting::part_icon(&self.catalogue, p)),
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
                let (label, blurb) = fitting::shop_label(&self.catalogue, p);
                let drawback = fitting::drawback(&self.catalogue, p);
                let desc = if fitting::is_system(&self.catalogue, p) || drawback.is_empty() { blurb } else { format!("Drawback: {drawback}") };
                let e = Entry::new(&format!("part:{p}"), &label).icon(&fitting::part_icon(&self.catalogue, p)).desc(&desc);
                if on_car(p) {
                    e.value("Fitted", Role::Green)
                } else if *p == fitting::SWAP && self.swap_donors(car).is_empty() {
                    e.value("Win another car first", Role::Muted).greyed()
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
        if let Some(p) = &self.systems.part_confirm {
            let (label, blurb) = fitting::shop_label(&self.catalogue, p);
            let drawback = fitting::drawback(&self.catalogue, p);
            let mut body = if drawback.is_empty() {
                format!("{} for the {}, {}. {blurb}", label, self.car_name(car), money(self.part_price(car, p)))
            } else {
                format!("{} for the {}, {}. {blurb} Drawback: {}.", label, self.car_name(car), money(self.part_price(car, p)), fitting::mid_sentence(&drawback))
            };
            if !self.has_free_slot(car, p) {
                body.push_str(" No free slot: it stays unfitted until you take a part off.");
            }
            let stats = if p == fitting::SWAP { vec![] } else { super::compare::sheet(self, &self.run_record(car), &fitting::with_part(&self.run_record(car), p, self.part_level(p))) };
            page.confirm = Some(ConfirmSpec { title: format!("Buy {}?", fitting::mid_sentence(&label)), body, stats, actions: vec![Action::new("Back", "run:cancel"), Action::new("Buy", "run:buy")], default_index: 1, back_index: 0 });
        }
    }

    pub(crate) fn run_goto(&mut self, s: Screen) {
        if s != Screen::Damage {
            self.systems.repair_confirm = false;
        }
        self.systems.run_screen = s;
        self.run_bump();
    }

    fn run_continue(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        let lobby = self.systems.lobby.as_ref().map(|l| (l.is_host(), l.draft_cards(run.k)));
        match lobby {
            None => {
                let pool = self.run_pool(&run);
                run.advance(&pool);
            }
            Some((host, cards)) if run.k + 1 < run.params.stages => {
                let cards = match cards {
                    Some(c) if host => c,
                    Some(c) => {
                        let pool = self.run_pool(&run);
                        run.shared_draft(&c, &pool)
                    }
                    None if host => {
                        let pool = self.run_pool(&run);
                        let c = run.roll_draft(&pool);
                        self.lobby_do(|l| l.send_draft(run.k, c.clone()));
                        c
                    }
                    None => {
                        self.lobby_do(|l| l.await_draft(run.k));
                        self.systems.run = Some(run);
                        return;
                    }
                };
                run.advance_with(&cards);
            }
            Some(_) => run.advance_with(&[]),
        }
        match run.phase {
            Phase::Victory => {
                self.profile.money += run.victory_bonus;
                self.run_finish_stats(&mut run, true);
                if !self.owns(&run.opponent) {
                    self.profile.cars.push(json!(run.opponent));
                    self.systems.run_gift = Some(run.opponent.clone());
                }
                self.systems.run_screen = Screen::Victory;
            }
            _ => self.systems.run_screen = Screen::Draft,
        }
        self.systems.run = Some(run);
        self.run_bump();
    }

    fn run_after_stage(&mut self) {
        let last = self.systems.run.as_ref().is_some_and(|r| r.k + 1 >= r.params.stages);
        if last {
            self.run_continue();
        } else {
            self.run_goto(Screen::Damage);
        }
    }

    fn hp_fraction(&self) -> f32 {
        self.car.damage.health_fraction() as f32
    }

    fn run_damage_repair(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        if !run.repair_advance() {
            self.systems.run = Some(run);
            return;
        }
        self.car.damage.repair();
        self.car.damage.engine_temp = 0.0;
        self.systems.run = Some(run);
        self.run_next_stage();
    }

    fn leaderboard_continue(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        if run.phase == Phase::Cleared {
            self.systems.run = Some(run);
            self.run_after_stage();
        } else {
            self.run_settle(&mut run);
            self.systems.run = Some(run);
        }
    }

    fn run_pick(&mut self, key: &str) {
        let Some(mut run) = self.systems.run.take() else { return };
        let Some(held) = run.pick(key) else {
            self.systems.run = Some(run);
            return;
        };
        if key == REPAIR {
            self.car.damage.repair();
            self.car.damage.engine_temp = 0.0;
        } else {
            let lost = self.car.damage.max_hp - self.car.damage.hp;
            self.profile.owned = fitting::with_part(&self.profile.owned, key, 1 + held);
            fitting::apply(self);
            let d = &mut self.car.damage;
            d.carry_hp(d.max_hp - lost);
        }
        self.systems.run = Some(run);
        self.run_next_stage();
    }

    fn run_next_stage(&mut self) {
        if self.run_build_stage() {
            self.systems.run_screen = Screen::Roadmap;
        } else if let Some(mut r) = self.systems.run.take() {
            r.halt();
            self.run_finish_stats(&mut r, false);
            self.systems.run = Some(r);
            self.systems.run_screen = Screen::Over;
        }
        self.run_bump();
    }

    fn run_car_half_length(&self, car: &str) -> f32 {
        fitting::field(&self.catalogue, &self.authored, &self.config, &fitting::record(car, &[])).map_or(self.half_length, |f| crate::load::hull_half(&f.setup.body, 2))
    }

    fn behind_ghost(&self, ghost: [f32; 2], dir: [f32; 2], car: &str) -> [f32; 2] {
        let back = self.config.f64("run_start_behind_ghost_cars") as f32 * self.run_car_half_length(car) * 2.0 / dir[0].hypot(dir[1]).max(1e-6);
        [ghost[0] - dir[0] * back, ghost[1] - dir[1] * back]
    }

    fn run_retry(&mut self) {
        self.run_again(Run::retry);
    }

    fn run_again(&mut self, spend: fn(&mut Run) -> bool) {
        let Some(mut run) = self.systems.run.take() else { return };
        if !spend(&mut run) {
            self.systems.run = Some(run);
            return;
        }
        if let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) {
            let (a, b) = (line[0], line[HEADING_LOOKAHEAD.min(line.len() - 1)]);
            let dir = [b[0] - a[0], b[1] - a[1]];
            self.stand_at_start(&run, run.ghost_line.first().copied().unwrap_or(a), dir);
        }
        self.respawn_mend();
        self.systems.run = Some(run);
        self.systems.run_screen = Screen::Stage;
        self.run_bump();
    }

    fn run_give_up(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        self.run_finish_stats(&mut run, false);
        self.systems.run = Some(run);
        self.systems.run_screen = Screen::Over;
        self.run_bump();
    }

    pub fn can_quit_run(&self) -> bool {
        self.systems.lobby.as_ref().is_none_or(|l| l.is_host())
    }

    pub fn run_quit(&mut self) {
        if !self.can_quit_run() {
            return;
        }
        self.lobby_quit();
        self.run_abandon();
    }

    pub(crate) fn run_abandon(&mut self) {
        self.stop_stage_replay();
        let unsettled = self.systems.run_screen == Screen::Waiting;
        let Some(mut run) = self.systems.run.take() else { return };
        if run.phase == Phase::Cleared {
            if unsettled {
                self.run_settle(&mut run);
            }
            if run.k + 1 >= run.params.stages {
                self.systems.run = Some(run);
                return self.run_continue();
            }
        }
        run.quit();
        self.run_finish_stats(&mut run, false);
        self.systems.run = Some(run);
        self.systems.run_screen = Screen::Over;
        self.run_bump();
    }

    pub fn run_hud(&self) -> Option<(f64, f64, Option<String>)> {
        let r = self.systems.run.as_ref()?;
        (r.phase == Phase::Driving && self.systems.spectate.is_none()).then(|| (r.delta_s(), r.left_m(), (r.penalty_s > 0.0).then(|| penalty_text(r.penalty_s))))
    }

    pub fn dev_finish_stage(&mut self) {
        let Some(run) = self.systems.run.as_mut().filter(|r| r.phase == Phase::Driving) else { return };
        let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) else { return };
        let end = line.len() - 1;
        run.progress = end;
        let (a, b) = (line[end.saturating_sub(HEADING_LOOKAHEAD)], line[end]);
        self.place_car_facing([b[0] as f64, b[1] as f64], [b[0] - a[0], b[1] - a[1]]);
    }

    pub(crate) fn run_reset_to_checkpoint(&mut self) -> bool {
        let Some(run) = self.systems.run.as_mut().filter(|r| r.phase == Phase::Driving) else { return false };
        let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) else { return false };
        let i = run.back_to_checkpoint();
        let (a, b) = (line[i], line[(i + HEADING_LOOKAHEAD).min(line.len() - 1)]);
        let charge = self.car.drivetrain.engine.nitrous_charge;
        self.place_car_facing([a[0] as f64, a[1] as f64], [b[0] - a[0], b[1] - a[1]]);
        self.car.drivetrain.engine.nitrous_charge = charge;
        true
    }

    pub fn run_countdown(&self) -> Option<i64> {
        let r = self.systems.run.as_ref()?;
        (r.phase == Phase::Countdown).then(|| r.countdown_s.ceil() as i64)
    }

    pub fn wrong_way(&self) -> bool {
        if !self.systems.run.as_ref().is_some_and(|r| r.off_route()) {
            return false;
        }
        let t = self.car.vehicle.transform.origin;
        let surface = self.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(t.x as f64, t.z as f64));
        surface.road > WRONG_WAY_ROAD_MIN
    }

    pub fn start_clock_text(&self) -> Option<String> {
        match self.systems.run.as_ref()?.phase {
            Phase::Driving => Some("GO".into()),
            _ => self.run_countdown().map(|n| format!("00:{n:02}")),
        }
    }
}

fn strip(run: &Run, done: usize, current: Option<usize>) -> Strip {
    Strip { stages: run.params.stages, done, current }
}

fn damage_choices(run: &Run, damage: &physics::damage::Damage, upgrades: usize) -> Vec<Entry> {
    let percent = (damage.hp / damage.max_hp.max(1e-9) * 100.0).round() as i64;
    let mut gain = format!("Health {percent}% -> 100%");
    if damage.cooling_broken {
        gain.push_str(", radiator fixed");
    }
    let mut repair = Entry::new("damage:repair", "Repair").icon("repair").desc(&gain);
    repair.note = "No upgrade this stage".into();
    let mut upgrade = Entry::new("damage:upgrade", "Upgrade car").icon("engine_swap").desc(&format!("Pick 1 of {upgrades} upgrades"));
    upgrade.note = format!("Start stage {} on {percent}% health", run.k + 2);
    vec![repair, upgrade]
}

pub fn stage_pay_text(p: &Params, mult: f64) -> String {
    let (first, last) = (p.stage_pay(mult, 0), p.stage_pay(mult, p.stages.saturating_sub(1)));
    if first == last { format!("{} a stage", money(first)) } else { format!("{} to {} a stage", money(first), money(last)) }
}

//! Ties a `Run` to the game: starting it against an opponent, building each stage on the roads, the per-tick clock, pay, the draft and the screens.

use super::levels::{Curve, Progress};
use super::stage::{self, Graph};
use super::{Params, Phase, Reason, Run, REPAIR};
use crate::fitting;
use crate::pages::common::{Entry, Row};
use crate::pages::confirm::{Action, ConfirmSpec};
use crate::pages::run::RunPage;
use crate::world_systems::roads;
use crate::Game;
use config::Value as Cv;
use serde_json::{json, Value};
use ui::theme::Role;

pub mod lobby_flow;
pub mod mp_menu;
pub mod roam;
pub mod spectate;

const DT: f64 = 1.0 / 60.0;
pub(crate) const STATS_KEY: &str = "run_stats";
/// Profile setting: the XP earned in all (the player's level follows from it).
pub(crate) const XP_KEY: &str = "run_xp";
/// Tries at finding a start whose roads allow a route of the asked length.
const START_TRIES: usize = 400;
/// Route samples ahead of the start the car's heading is read from.
const HEADING_LOOKAHEAD: usize = 4;

/// The key of the car pick's button that opens the parts of the car the cards are on.
pub const FIT_PARTS: &str = "fit";
/// How much of the tape's width the crowd behind it spreads over.
const CROWD_SPREAD: f64 = 0.7;
/// How high a coin's centre floats over the road.
const COIN_LIFT_M: f32 = 1.0;
const SEED_MIX: u64 = 0x9E37_79B9_7F4A_7C15;

/// Which screen the run menus show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Main,
    /// Pick the car to race: the unlocked ones, and the rest greyed with the level that opens them.
    Opponents,
    /// Pick which owned car to drive against it.
    Cars,
    /// The owned cars and what is fitted to each.
    Garage,
    /// One car's parts: buy them, fit them, take them off.
    Parts,
    Stats,
    /// The roadmap before a stage: where the run stands, and the button that starts the countdown.
    Roadmap,
    /// A stage is on: no screen.
    Stage,
    /// Just past the finish line: the car brakes to a stop while the margin over the ghost shows; Continue starts the replay.
    Finish,
    /// The stage just driven, replayed on a loop under the director camera, before its results.
    Replay,
    Cleared,
    /// The stage's XP reached a new level: what it gave and which opponents it opened.
    Draft,
    /// A stage was lost (wrecked or too slow) with a free retry left: retry it or give up.
    Failed,
    Over,
    /// The run is won; if it handed over the opponent's car, the car spins on show (`pages::gift`).
    Victory,
    /// Free roam is on and the car is being driven: no screen.
    Roam,
    RoamCars,
    RoamParts,
    RoamMap,
    /// Create or join a lobby, or leave the one this player is in.
    Multiplayer,
    /// Typing a lobby's room code.
    JoinCode,
    /// The host picked a rally: join it or not.
    Invite,
    /// This player picked a car; the others haven't yet.
    WaitStart,
    /// This player's stage is over (finished or wrecked): watching the others until everyone is done.
    Waiting,
}

pub use super::stats::Stats;

fn money(n: i64) -> String {
    ui::number::money(n)
}

fn time_text(s: f64) -> String {
    let s = s.max(0.0);
    format!("{}:{:04.1}", (s / 60.0) as i64, s % 60.0)
}

/// The delta readout: "-1.2" ahead of the target pace, "+3.4" behind.
pub fn delta_text(delta_s: f64) -> String {
    format!("Target time: {}{:.2}s", if delta_s <= 0.0 { "-" } else { "+" }, delta_s.abs())
}

/// The cut penalty's line, under the target time.
pub fn penalty_text(penalty_s: f64) -> String {
    format!("Cut penalty: +{penalty_s:.2}s")
}

/// The stage's tapes as pairs of 3D ground points.
pub fn tape_points(g: &Game) -> Vec<[[f32; 3]; 2]> {
    let at = |p: [f32; 2]| [p[0], g.ground_height(p[0] as f64, p[1] as f64) as f32, p[1]];
    g.systems.run_tapes.iter().map(|t| [at(t.a), at(t.b)]).collect()
}

/// The profile setting that hides the racing line when false.
pub const RACING_LINE_KEY: &str = "racing_line";
/// How far ahead and behind the car chevrons are drawn: seen almost edge-on from the driver's seat, they are under a few pixels past this.
const LINE_AHEAD_M: f32 = 150.0;
const LINE_BEHIND_M: f32 = 12.0;
const LINE_LIFT_M: f32 = 0.08;
/// Metres from one chevron to the next, and the length their slope is read over.
const CHEVRON_GAP_M: f32 = 3.0;
const CHEVRON_SPAN_M: f32 = 0.7;
/// The range of speed over a chevron's limit across which it turns from go to brake.
const BRAKE_BLEND_MPS: f64 = 4.0;

/// One chevron of the racing line: its place above the ground, the way it points and how much it says brake (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chevron {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub brake: f32,
}

/// Whether the racing line is drawn on the road (on unless switched off).
pub fn racing_line_on(g: &Game) -> bool {
    g.profile.get_setting(RACING_LINE_KEY).and_then(Value::as_bool).unwrap_or(true)
}

/// The chevrons of the drawn racing line around the car, fixed to the road; empty outside a stage or when switched off.
pub fn racing_line_chevrons(g: &Game) -> Vec<Chevron> {
    let Some(r) = g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving) && racing_line_on(g)) else { return Vec::new() };
    let v = g.car.vehicle.linear_velocity;
    let speed = v.x.hypot(v.z) as f64;
    let ground = |p: [f32; 2]| g.ground_height(p[0] as f64, p[1] as f64) as f32 + LINE_LIFT_M;
    let here: f32 = r.shown_line.windows(2).take(r.progress).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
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

/// The stage's coins still standing, floating above the road.
pub fn coin_points(g: &Game) -> Vec<[f32; 3]> {
    let Some(r) = g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving)) else { return Vec::new() };
    r.coins.iter().map(|p| [p[0], g.ground_height(p[0] as f64, p[1] as f64) as f32 + COIN_LIFT_M, p[1]]).collect()
}

/// The catalogue id of the car the ghost shows, while a stage is on.
pub fn ghost_car(g: &Game) -> Option<&str> {
    g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving)).map(|r| r.opponent.as_str())
}

/// The tyre grip multiplier of the road at `p` (tarmac or gravel), as the player's car gets it.
fn road_grip(g: &Game, p: [f32; 2]) -> f32 {
    let surface = g.surface.as_ref().map_or([1.0, 0.0], |s| s.surface_at(p[0] as f64, p[1] as f64));
    let c = &g.config;
    engine_sim::tire::surface_blend(c.f64("grass_grip"), c.f64("gravel_grip"), c.f64("tarmac_grip"), surface) as f32
}

fn weather_mult(cat: &config::Catalogue, c: &config::Config, weather: &str) -> f64 {
    cat.weather.iter().find(|w| w.get("id").and_then(Cv::as_str) == Some(weather)).and_then(|w| w.get("grip_mult")).and_then(Cv::as_str).map_or(1.0, |k| c.f64(k))
}

/// How much harder or softer than the stage table this opponent drives, so every rally is as close as the first.
pub fn ghost_effort(cat: &config::Catalogue, car: &str) -> f64 {
    config::Catalogue::by_id(&cat.cars, car).and_then(|s| s.get("ghost_effort")).and_then(config::Value::as_f64).unwrap_or(1.0)
}

/// Catalogue car `id`, stock, as the speed profile sees it with `weather`'s grip: what an opponent's ghost drives.
pub fn stock_car(cat: &config::Catalogue, authored: &config::Config, c: &config::Config, id: &str, weather: &str) -> Option<super::target::Car> {
    let f = fitting::field(cat, authored, c, &fitting::record(id, &[]))?;
    let mut car = sim_fielded(c, &f.cfg);
    car.grip *= weather_mult(cat, c, weather);
    Some(car)
}

/// A fielded car (`fitting::field`'s config) as the speed profile sees it, dry.
pub fn sim_fielded(c: &config::Config, cfg: &config::Config) -> super::target::Car {
    // The pace model has no button to hold, so the tank counts as a little extra torque spread over the whole stage.
    let boosted;
    let cfg = if cfg.f64("nitrous_tank_seconds") > 0.0 {
        let mut b = cfg.clone();
        let share = (cfg.f64("nitrous_tank_seconds") / c.f64("run_sim_nitrous_full_s")).min(1.0);
        let _ = b.set_num("peak_torque", cfg.f64("peak_torque") * (1.0 + cfg.f64("nitrous_boost_gain") * share));
        boosted = b;
        &boosted
    } else {
        cfg
    };
    let awd = cfg.get("drive_mode").and_then(Cv::as_i64) == Some(1);
    let load_sens = cfg.f64("tire_load_sensitivity");
    let width = (cfg.f64("wheel_width_front") + cfg.f64("wheel_width_rear")) * 0.5;
    // A lighter car presses each tyre less, which the tyres reward with more grip per newton.
    let load = engine_sim::tire::load_factor(cfg.f64("tire_ref_pressure"), load_sens, cfg.f64("mass") * 9.81 / 4.0, width);
    super::target::Car {
        mass_kg: cfg.f64("mass"),
        power_w: fitting::power_w(cfg) * c.f64("run_sim_power_frac"),
        drag: cfg.f64("drag_coefficient"),
        grip: (cfg.f64("wheel_friction_slip_front") + cfg.f64("wheel_friction_slip_rear")) * 0.5 * c.f64("run_sim_grip") * load,
        downforce: cfg.f64("downforce_front") + cfg.f64("downforce_rear"),
        load_sens,
        // `brake_torque` works on each front wheel by the bias twice over, and once on the rear axle (`Drivetrain::step`).
        brake_n: 2.0 * cfg.f64("brake_torque") * (1.0 + cfg.f64("brake_bias")) / cfg.f64("wheel_radius"),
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

/// The share of the car's weight that pulling away shifts from the front wheels to the rear.
const WEIGHT_TRANSFER: f64 = 0.12;
/// The share of peak-torque revs a launch is held at on the slipping clutch.
const LAUNCH_REVS: f64 = 0.5;

/// The best gear's drive at each whole m/s up to the car's top speed, from the same engine figures the driven car runs on.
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

/// Half the time either side the pace's speed and turn are measured over.
const GHOST_SAMPLE_S: f64 = 0.25;

/// What the target pace's ghost car is doing, and the stage clock it is read at; `None` outside a stage.
pub fn ghost_motion(g: &Game) -> Option<(f64, super::ghost::Motion)> {
    let r = g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving))?;
    let at = |s: f64| super::target::at_time(&r.ghost_line, &r.pace, s);
    let t = r.elapsed_s;
    let (here, dir) = at(t)?;
    let (a, da) = at(t - GHOST_SAMPLE_S)?;
    let (b, db) = at(t + GHOST_SAMPLE_S)?;
    let yaw = |d: [f32; 2]| (-d[0]).atan2(-d[1]);
    let turned = (yaw(db) - yaw(da) + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let h = GHOST_SAMPLE_S as f32;
    let (v0, v1) = ((here[0] - a[0]).hypot(here[1] - a[1]) / h, (b[0] - here[0]).hypot(b[1] - here[1]) / h);
    let surface = g.surface.as_ref().map_or([1.0, 0.0], |s| s.surface_at(here[0] as f64, here[1] as f64));
    let c = &g.config;
    let slip = engine_sim::tire::surface_blend(c.f64("grass_slip_peak"), c.f64("gravel_slip_peak"), c.f64("tarmac_slip_peak"), surface);
    let motion = super::ghost::Motion {
        at: here,
        yaw: yaw(dir),
        yaw_rate: turned / (2.0 * h),
        speed: (v0 + v1) * 0.5,
        accel: (v1 - v0) / h,
        grip: r.ghost_grip as f32 * road_grip(g, here),
        max_drift: physics::car::peak_grip_angle(slip) as f32,
    };
    Some((t, motion))
}

/// The ghost's suspension and lean tuning (`run_ghost_*`).
pub fn ghost_tune(g: &Game) -> super::ghost::Tune {
    let f = |k: &str| g.config.f64(k) as f32;
    super::ghost::Tune { spring_hz: f("run_ghost_spring_hz"), damping: f("run_ghost_damping"), roll_per_g: f("run_ghost_roll_deg_per_g").to_radians(), pitch_per_g: f("run_ghost_pitch_deg_per_g").to_radians() }
}

impl Game {
    /// The XP curve (`run_level_xp_*`).
    pub fn xp_curve(&self) -> Curve {
        Curve { base: self.config.f64("run_level_xp_base"), growth: self.config.f64("run_level_xp_growth") }
    }

    /// All the XP earned so far.
    pub fn run_xp(&self) -> i64 {
        self.profile.get_setting(XP_KEY).and_then(Value::as_i64).unwrap_or(0)
    }

    /// The player's level and how far into it they are.
    pub fn run_level(&self) -> Progress {
        self.xp_curve().progress(self.run_xp())
    }

    /// Adds `xp`; returns the levels gained.
    pub fn add_xp(&mut self, xp: i64) -> i64 {
        let before = self.run_level().level;
        self.profile.set_setting(XP_KEY, json!(self.run_xp() + xp.max(0)), 0.0);
        self.run_level().level - before
    }

    /// The most a system or part can be levelled to.
    pub(crate) fn level_max(&self) -> i64 {
        self.config.f64("run_level_max") as i64
    }

    /// What changing the driven car from record `before` to `after` does, as one line ("+50 hp"); part `id`'s
    /// blurb when the change reads as nothing.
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

    /// A run is being driven (any stage phase).
    pub fn run_active(&self) -> bool {
        self.systems.run.as_ref().is_some_and(|r| matches!(r.phase, Phase::Countdown | Phase::Driving))
    }

    /// A stage is being driven past the green light, so the replay records it.
    pub fn run_driving(&self) -> bool {
        self.systems.run_screen == Screen::Stage && self.systems.run.as_ref().is_some_and(|r| r.phase == Phase::Driving)
    }

    /// Just past the finish: the car is braked to a stop on its own while the finish screen shows, or while a lobby waits for the others.
    pub(crate) fn run_finishing(&self) -> bool {
        matches!(self.systems.run_screen, Screen::Finish | Screen::Waiting)
    }

    /// The car is held on the line (countdown, or a screen between stages).
    pub(crate) fn run_held(&self) -> bool {
        self.systems.run.as_ref().is_some_and(|r| r.phase == Phase::Countdown)
    }

    pub fn car_price(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("price")).and_then(Cv::as_i64).unwrap_or(0)
    }

    /// The player level at which the car can be raced.
    pub fn car_level(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("level")).and_then(Cv::as_i64).unwrap_or(1)
    }

    /// Every car that can ever be raced, cheapest first: all but the one a new player starts with.
    pub fn opponents(&self) -> Vec<String> {
        let starter = self.authored.get("level_car_id").and_then(Cv::as_str).unwrap_or("");
        let mut ids: Vec<String> = self.catalogue_ids().into_iter().filter(|id| id != starter).collect();
        ids.sort_by_key(|id| self.car_price(id));
        ids
    }

    pub fn opponent_open(&self, id: &str) -> bool {
        self.car_level(id) <= self.lobby_min_level().unwrap_or(self.run_level().level) && self.opponents().iter().any(|o| o == id)
    }

    pub fn owns(&self, id: &str) -> bool {
        self.owned_ids().iter().any(|o| o == id)
    }

    pub(crate) fn car_name(&self, id: &str) -> String {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("name")).and_then(Cv::as_str).unwrap_or(id).to_string()
    }

    /// The player's cars, cheapest first, which puts the fastest last.
    fn owned_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.profile.cars.iter().filter_map(|c| c.as_str().or_else(|| c.get("model_id").and_then(Value::as_str)).map(String::from)).collect();
        ids.sort_by_key(|id| self.car_price(id));
        ids
    }

    /// Every catalogue car id, in catalogue order.
    pub fn catalogue_ids(&self) -> Vec<String> {
        self.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(Cv::as_str).map(String::from)).collect()
    }

    /// A car's stock power, weight and layout in one line.
    fn car_figures(&self, id: &str) -> String {
        let Some(f) = fitting::field(&self.catalogue, &self.authored, &self.config, &fitting::record(id, &[])) else { return String::new() };
        format!("{:.0} hp, {:.0} kg, {}", fitting::power_w(&f.cfg) / fitting::W_PER_HP, f.cfg.f64("mass"), fitting::drive_text(f.drive_mode))
    }

    fn slots_text(&self, id: &str) -> String {
        match self.fitted_parts(id).len() {
            0 => "Stock".into(),
            1 => "1 part fitted".into(),
            n => format!("{n} parts fitted"),
        }
    }

    /// The level's rally start and finish points: where the menu's backdrop may park.
    fn run_points(&self) -> Vec<[f32; 2]> {
        let Some(j) = self.level.as_ref().map(|l| &l.json) else { return vec![] };
        j["rallies"].as_array().into_iter().flatten().flat_map(|r| ["start", "finish"].into_iter().filter_map(move |k| Some([r[k]["x"].as_f64()? as f32, r[k]["z"].as_f64()? as f32]))).collect()
    }

    /// Opens the run menus once the world is up; later calls do nothing.
    pub fn run_menu_boot(&mut self) {
        if self.systems.run_booted {
            return;
        }
        self.systems.run_booted = true;
        // A run quit with the game closed leaves its parts and levels on the saved car.
        self.run_strip_parts();
        self.run_go_main();
    }

    /// Back to the main screen: the run is cleared, the car is mended and put at a random scenic start line.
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

    /// The car's own parts and look again, as the garage has them, mended.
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

    /// A random rally start as the menu's backdrop: the car is parked there.
    pub(crate) fn run_scenic(&mut self) {
        let pts = self.run_points();
        if pts.is_empty() {
            return;
        }
        let mut rng = super::rng::Rng::new(self.run_seed());
        let p = pts[rng.below(pts.len())];
        self.respawn_mend();
        self.place_car_on([p[0] as f64, p[1] as f64]);
        self.systems.run_scenic = Some(p);
    }

    /// Starts a run in owned car `id` against `opponent`: its fitted parts at level 1, the first stage on the line.
    pub fn run_start(&mut self, id: &str, opponent: &str) -> bool {
        if !self.owns(id) || !self.opponent_open(opponent) {
            return false;
        }
        let mut params = Params::from_config(&self.config);
        params.rally = self.opponents().iter().position(|o| o == opponent).unwrap_or(0);
        let mut stats = self.run_stats();
        stats.runs += 1;
        self.save_stats(&stats);
        self.systems.run_confirm = None;
        fitting::switch_to(self, id);
        self.profile.owned = self.run_record(id);
        fitting::apply(self);
        self.respawn_mend();
        self.systems.run = Some(Run::new(id, opponent, self.price_scale(opponent), self.run_seed(), params));
        if !self.run_build_stage() {
            self.systems.run = None;
            self.run_restore_car();
            return false;
        }
        self.systems.run_screen = Screen::Roadmap;
        self.run_bump();
        true
    }

    /// The driven car back to stock.
    pub(crate) fn run_strip_parts(&mut self) {
        self.profile.owned["parts"] = json!([]);
        fitting::apply(self);
    }

    /// Builds the stage `run.k`, puts the car on its line and starts the countdown.
    fn run_build_stage(&mut self) -> bool {
        let Some(mut run) = self.systems.run.take() else { return false };
        let ok = self.run_place_stage(&mut run);
        self.systems.run = Some(run);
        ok
    }

    fn run_place_stage(&mut self, run: &mut Run) -> bool {
        // A snow stage turns the whole map snowy before anything is built or timed (and a stage after one turns it back).
        self.set_world_snow(run.params.weather_for(run.k) == crate::world_systems::weather::SNOW);
        self.systems.tape = Default::default();
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return false };
        let roads = &terrain.bake.roads;
        let adj = self.systems.graph.get_or_insert_with(|| roads::graph(roads)).clone();
        let pos: Vec<[f32; 2]> = roads.sx.iter().zip(&roads.sz).map(|(x, z)| [*x, *z]).collect();
        if pos.len() < 2 {
            return false;
        }
        let target = run.params.stage_m(run.k) as f32;
        let (clear, tail) = (run.params.clear_m, run.params.tail_m);
        let height: Vec<f32> = pos.iter().map(|p| terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
        let g = Graph { pos: &pos, adj: &adj, height: &height };
        let mut found = None;
        let spent = std::mem::take(&mut run.spent);
        let mut rng = run.stage_rng();
        for _ in 0..START_TRIES {
            let from = rng.below(pos.len());
            if let Some(st) = stage::build(&g, from, None, target + models::start_lines::LEN as f32, clear, tail, &spent, &mut rng).and_then(|st| stage::start_on_straight(&g, st)) {
                found = Some(st);
                break;
            }
        }
        run.spent = spent;
        let Some(stage) = found else {
            eprintln!("rally run: no {target} m stage found in {START_TRIES} tries");
            return false;
        };
        run.spent.extend(stage::road_of(&g, &stage.ids));
        let a = stage.line[0];
        let b = stage.line[HEADING_LOOKAHEAD.min(stage.line.len() - 1)];
        let dir = [b[0] - a[0], b[1] - a[1]];
        let back = self.config.f64("run_start_back_m") as f32 / dir[0].hypot(dir[1]).max(1e-6);
        let start = [a[0] - dir[0] * back, a[1] - dir[1] * back];
        let mine = self.behind_ghost(start, dir);
        self.place_car_facing([mine[0] as f64, mine[1] as f64], dir);
        self.systems.stunt_base = self.systems.stunts.earned;
        // Each stage starts with straight wheels, fresh dampers and a cool engine; only lost HP carries over.
        self.car.damage.reset_wheel_toe();
        self.car.damage.damper_wear = [0.0; 4];
        self.car.damage.engine_temp = 0.0;
        let h: Vec<f32> = stage.ids.iter().map(|&i| height[i]).collect();
        let weather = run.params.weather_for(run.k);
        let Some(mut car) = stock_car(&self.catalogue, &self.authored, &self.config, &run.opponent, weather) else { return false };
        let effort = run.params.effort(run.k) * ghost_effort(&self.catalogue, &run.opponent);
        car.ease(effort);
        let c = &self.config;
        let line = super::target::Line { margin_m: c.f64("run_line_margin_m") as f32, iters: c.f64("run_line_iters") as usize, shortness: c.f64("run_line_shortness") as f32 };
        let widths: Vec<f32> = stage.ids.iter().map(|&i| roads.sw.get(i).copied().unwrap_or(0.0)).collect();
        // The ghost sets off just behind the line, the car a little further back.
        let raced: Vec<[f32; 2]> = std::iter::once(start).chain(super::target::racing_line(&stage.line, &widths, line)).collect();
        run.shown_line = super::target::racing_line(&stage.line, &widths, super::target::Line { margin_m: c.f64("run_draw_line_margin_m") as f32, ..line });
        let grip: Vec<f32> = raced.iter().map(|&p| road_grip(self, p)).collect();
        let raced_h: Vec<f32> = h.first().copied().into_iter().chain(h.iter().copied()).collect();
        let pace = super::target::times(&raced, &raced_h, &grip, &car);
        let mut own = sim_fielded(&self.config, &self.fitted);
        own.grip *= weather_mult(&self.catalogue, &self.config, weather) * self.config.f64("run_draw_brake_grip");
        run.brake_limit = super::target::limits(&run.shown_line, &h, &run.shown_line.iter().map(|&p| road_grip(self, p)).collect::<Vec<_>>(), &own);
        run.ghost_line = raced;
        run.ghost_grip = car.grip;
        self.set_tapes(&stage);
        self.systems.forced_weather = run.params.weather_for(run.k).to_string();
        let coins = super::target::bend_coins(&stage.line, &widths, &run.ghost_line[1..], self.config.f64("run_coin_bend_radius_m"), run.params.coin_gap_m as f32, self.config.f64("run_coin_edge_m") as f32, self.config.f64("run_coin_line_clear_m") as f32);
        run.begin_stage(stage, pace);
        run.set_coins(coins);
        true
    }

    /// Tape across every road the route leaves untaken, with a crowd behind each; the crowd is the level's extra spectator groups.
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

    /// A start line where the stage starts and one where it finishes, each facing along the route.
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
        // Each line is turned to the road over its own half length, not just its first few samples.
        let far = |mut ids: Box<dyn Iterator<Item = usize> + '_>, from: usize| ids.find(|&i| (stage.line[i][0] - stage.line[from][0]).hypot(stage.line[i][1] - stage.line[from][1]) >= models::start_lines::LEN as f32 / 2.0);
        [at(0, far(Box::new(0..n), 0).unwrap_or(n - 1), "start"), at(n - 1, far(Box::new((0..n).rev()), n - 1).unwrap_or(0), "finish")].into_iter().flatten().collect()
    }

    /// The tape, lines and crowds of the stage are gone.
    fn clear_tapes(&mut self) {
        self.systems.run_tapes.clear();
        self.show_lines(&[]);
        if let Some(s) = self.spectators.as_mut() {
            s.set_extra(vec![], &mut self.world);
        }
    }

    /// The upgrades a draft deals from: the systems and an AWD conversion. Bought parts have no cards of their own, they level up with a system.
    pub fn run_pool(&self, run: &Run) -> Vec<String> {
        let awd = fitting::kit_mode(fitting::AWD_KIT) == Some(fitting::stock_mode(&self.catalogue, &run.car)) || self.fitted_parts(&run.car).iter().any(|p| p == fitting::AWD_KIT);
        let kit = (!awd).then(|| fitting::AWD_KIT.to_string());
        fitting::systems(&self.catalogue).into_iter().chain(kit).filter(|k| run.level(k) < fitting::max_level(&self.catalogue, k, run.params.level_max)).collect()
    }

    /// One game tick of the run: clock, progress, and the end of a stage.
    pub(crate) fn tick_run(&mut self) {
        if self.systems.run_screen == Screen::Roadmap {
            return;
        }
        let Some(mut run) = self.systems.run.take() else { return };
        let t = self.car.vehicle.transform.origin;
        let stunts = self.systems.stunts.earned - self.systems.stunt_base;
        let wrecked = self.systems.wrecked;
        let was = run.phase;
        let had = run.coins_got;
        let changed = run.tick(DT, [t.x, t.z], wrecked, stunts);
        if run.coins_got > had {
            // Shown like a stunt's pay, though it is paid with the stage at the finish.
            let n = run.coins_got - had;
            self.stat(|s| s.add("coins", n as f64));
            let text = if n > 1 { format!("Coins x{n} +{}", money(n * run.coin_value())) } else { format!("Coin +{}", money(run.coin_value())) };
            self.systems.stunts.say(text, self.config.f64("stunt_message_s"));
            self.audio.play_beep(self.config.f64("stunt_sfx_freq_hz"), self.config.f64("stunt_sfx_duration_s"), 0.0);
        }
        if changed && run.phase != was {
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

    /// A stage's end, alone or once the lobby has settled it: pay, or the failed / over screen.
    pub(crate) fn run_settle(&mut self, run: &mut Run) {
        match run.phase {
            Phase::Cleared => {
                let margin = run.target_s - run.total_s();
                self.stat(|s| s.best("best_margin_s", margin));
                self.profile.money += run.pay.stage + run.pay.fast + run.pay.coins;
                // XP is the stage's whole pay; the screen shows the bar filling from where it stood before.
                run.xp_from = self.run_xp();
                self.add_xp(run.pay.total());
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

    fn run_finish_stats(&mut self, run: &Run, won: bool) {
        self.flush_driving();
        let mut s = self.run_stats();
        let cleared = run.k as i64 + if matches!(run.phase, Phase::Victory) { 1 } else { 0 };
        s.stages += cleared;
        s.best_stage = s.best_stage.max(cleared);
        s.earned += run.earned;
        s.wins += won as i64;
        self.save_stats(&s);
    }

    /// The current screen's model; `None` while a stage is on.
    pub fn run_page(&self) -> Option<RunPage> {
        let owned = self.owned_ids();
        let mut page = RunPage { id: format!("{:?}", self.systems.run_screen), ..Default::default() };
        match self.systems.run_screen {
            Screen::Stage => return None,
            Screen::Roam | Screen::RoamCars | Screen::RoamParts | Screen::RoamMap => {
                self.roam_page(&mut page)?;
            }
            Screen::Multiplayer | Screen::JoinCode => return self.mp_page(self.systems.run_screen),
            Screen::Invite | Screen::WaitStart | Screen::Waiting => return self.lobby_page(self.systems.run_screen),
            Screen::Main => {
                page.title = "TAPPA".into();
                page.entries = vec![
                    Entry::new("start", "Race").icon("race").desc("Pick an opponent, win their car"),
                    Entry::new("garage", "Garage").icon("garage").desc("Buy and fit parts"),
                    Entry::new("roam", "Free roam").icon("roam").desc("Drive anywhere in any car with any upgrade"),
                ];
                if self.systems.can_multiplayer {
                    page.entries.push(Entry::new("mp", "Multiplayer").icon("multiplayer").desc("Race a rally with friends"));
                }
                page.entries.extend([
                    Entry::new("stats", "Stats").icon("stats"),
                    Entry::new("settings", "Settings").icon("settings"),
                ]);
                if self.systems.can_quit {
                    page.entries.push(Entry::new("quit_game", "Quit game").icon("quit"));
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
                        let mut e = Entry::new(&format!("opp:{id}"), &format!("Rally {}", n + 1)).car(id).desc(&format!("Opponent: {}", self.car_name(id)));
                        e.subtitle = self.car_figures(id);
                        if self.opponent_open(id) {
                            let pay = stage_pay_text(&params, self.price_scale(id));
                            // Only a rally still to be won stands out.
                            e.dim_extra = owned.contains(id);
                            e.extra = if e.dim_extra { format!("Won, {pay}") } else { pay };
                        } else {
                            (e.greyed, e.dim_extra) = (true, true);
                            e.extra = format!("Level {}", self.car_level(id));
                            e.role = Some(Role::Level);
                        }
                        e
                    })
                    .collect();
                let rallies = self.opponents();
                let next = rallies.iter().position(|id| self.opponent_open(id) && !owned.contains(id)).or_else(|| rallies.iter().rposition(|id| self.opponent_open(id)));
                page.selected = rallies.iter().position(|id| *id == self.systems.run_opponent).or(next).unwrap_or(0);
                page.back_key = Some("back".into());
            }
            Screen::Cars => {
                page.title = format!("vs {}: pick your car", self.car_name(&self.systems.run_opponent));
                page.header = vec!["Your cars with the parts fitted".into()];
                page.entries = owned.iter().map(|id| Entry::new(&format!("car:{id}"), &self.car_name(id)).car(&self.garage_model(id)).desc(&self.car_figures(id)).extra(&self.slots_text(id), false)).collect();
                page.selected = owned.iter().position(|id| *id == self.systems.parts_car).unwrap_or(0);
                page.actions = vec![Entry::new(FIT_PARTS, "Fit parts")];
                page.back_key = Some("back".into());
            }
            Screen::Garage => {
                page.title = "Garage".into();
                page.header = vec![money(self.profile.money)];
                page.header_roles = vec![Role::Money];
                page.entries = owned.iter().map(|id| Entry::new(&format!("car:{id}"), &self.car_name(id)).car(&self.garage_model(id)).desc(&self.slots_text(id))).collect();
                let left = self.catalogue.cars.len().saturating_sub(owned.len());
                if left > 0 {
                    page.entries.push(Entry::new("", &format!("{left} to win")).icon("trophy").desc("Race opponents to win cars").greyed());
                }
                page.selected = owned.iter().position(|id| *id == self.systems.parts_car).unwrap_or(0);
                page.back_key = Some("back".into());
            }
            Screen::Parts => self.parts_page(&mut page),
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
                    ink("Best run", format!("{} stages", s.best_stage), "Racing"),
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
                page.roadmap = Some(crate::pages::roadmap::Roadmap { stages: run.params.stages, done: run.k, retries: run.retries_left, opponent: self.car_name(&run.opponent) });
                page.entries = vec![Entry::new("go", &format!("Start stage {}", run.k + 1)).icon("resume_run")];
            }
            Screen::Finish => {
                let run = self.systems.run.as_ref()?;
                page.replay = true;
                page.header = vec![finish_line(run.target_s - run.total_s())];
                if run.penalty_s > 0.0 {
                    page.header.push(format!("Includes a {:.2} s cut penalty", run.penalty_s));
                }
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Replay => {
                page.replay = true;
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Cleared => {
                let run = self.systems.run.as_ref()?;
                page.results = Some(crate::pages::results::Results {
                    title: format!("Stage {} cleared", run.k + 1),
                    time: if run.penalty_s > 0.0 {
                        format!("Time {}   Cut penalty +{:.2}s   Target {}", time_text(run.elapsed_s), run.penalty_s, time_text(run.target_s))
                    } else {
                        format!("Time {}   Target {}", time_text(run.elapsed_s), time_text(run.target_s))
                    },
                    lines: vec![("Stage pay", run.pay.stage), ("Speed bonus", run.pay.fast), ("Coins", run.pay.coins), ("Stunts", run.pay.stunts)],
                    purse: self.profile.money,
                    xp: Some(crate::pages::results::XpGain { from: run.xp_from, gained: run.pay.total(), curve: self.xp_curve(), opens: self.opened_since(run.xp_from).iter().map(|id| self.car_name(id)).collect::<Vec<_>>().join(", ") }),
                });
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::Draft => {
                let run = self.systems.run.as_ref()?;
                page.title = format!("Stage {} done: pick one", run.k + 1);
                page.header = vec!["Levels last for this run".into()];
                page.entries = run
                    .offer
                    .iter()
                    .map(|k| {
                        if k == REPAIR {
                            Entry::new(k, "Repair").icon("repair").desc("Fully repair the car")
                        } else {
                            let (label, _) = fitting::part_label(&self.catalogue, k);
                            let (at, owned) = (run.level(k), &self.profile.owned);
                            let mut e = Entry::new(k, &label).icon(&fitting::part_icon(&self.catalogue, k)).desc(&self.part_change(k, owned, &fitting::with_part(owned, k, at + 1)));
                            let top = fitting::max_level(&self.catalogue, k, run.params.level_max);
                            e.extra = format!("Level {at} -> {}", if at + 1 >= top { "Max".to_string() } else { (at + 1).to_string() });
                            e.role = Some(Role::Level);
                            let too: Vec<String> = self.fitted_parts(&run.car).iter().filter(|p| fitting::follows(&self.catalogue, p) == Some(k.as_str())).map(|p| fitting::part_label(&self.catalogue, p).0).collect();
                            if !too.is_empty() {
                                e.subtitle = format!("{} too", too.join(", "));
                            }
                            e
                        }
                    })
                    .collect();
                if let Some(k) = &self.systems.run_confirm {
                    let (label, _) = fitting::part_label(&self.catalogue, k);
                    let owned = &self.profile.owned;
                    let stats = super::compare::sheet(self, owned, &fitting::with_part(owned, k, run.level(k) + 1));
                    // The way out is on the left, going ahead on the right.
                    let mut actions = vec![Action::new("Cancel", "run:cancel"), Action::new(&format!("Take {label}"), "run:take")];
                    let mut body = String::new();
                    if self.car.damage.cooling_broken {
                        actions.insert(1, Action::new("Repair", "run:repair"));
                        body = "Radiator damaged: without a repair the engine may overheat before the end of the next stage.".into();
                    }
                    page.confirm = Some(ConfirmSpec { title: format!("Take {}?", label.to_lowercase().replace("awd", "AWD")), body, stats, actions, default_index: 1, back_index: 0 });
                }
            }
            Screen::Failed => {
                let run = self.systems.run.as_ref()?;
                page.list = true;
                page.title = format!("Stage {} failed", run.k + 1);
                let mut header = vec![if run.phase == Phase::Over(Reason::Wrecked) { "Wrecked".to_string() } else { format!("Too slow: {}   Target {}", time_text(run.total_s()), time_text(run.target_s)) }];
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
                    Phase::Over(Reason::TooSlow) => "Too slow".to_string(),
                    Phase::Over(Reason::Wrecked) => "Wrecked".to_string(),
                    Phase::Over(Reason::Quit) => "You quit".to_string(),
                    _ => format!("You beat the {}", self.car_name(&run.opponent)),
                };
                let totals = [format!("Stages cleared {} of {}", run.k + won as usize, run.params.stages), format!("Earned {}", money(run.earned)), format!("Money {}", money(self.profile.money))];
                // A won car turns the victory screen into its prize: the car pops in above the run's totals.
                if let Some(id) = self.systems.run_gift.as_ref().filter(|_| won) {
                    let lines = totals.into_iter().zip([ui::theme::INK, ui::theme::GOLD, ui::theme::GOLD]).collect();
                    page.gift = Some(crate::pages::gift::Gift { car: id.clone(), name: self.car_name(id), beat: why, lines });
                    page.entries = vec![Entry::new("garage", "Garage"), Entry::new("menu", "Main menu")];
                    return Some(page);
                }
                page.list = true;
                page.title = if won { "Victory".into() } else { "Run over".into() };
                page.header = std::iter::once(why).chain(totals).collect();
                page.header_roles = vec![if won { Role::Green } else { Role::Red }, Role::Ink, Role::Money, Role::Money];
                page.footer = vec![Entry::new("menu", "Main menu")];
            }
        }
        self.lobby_dress(&mut page);
        Some(page)
    }

    /// A card on a run screen was pressed.
    pub fn run_key(&mut self, key: &str) {
        if self.roaming() {
            return self.roam_key(key);
        }
        if self.mp_key(key) || self.lobby_key(key) {
            return;
        }
        match (self.systems.run_screen, key) {
            (Screen::Main, "roam") => self.roam_start(),
            (Screen::Main, "start") => {
                self.systems.run_opponent.clear();
                self.run_goto(Screen::Opponents);
            }
            (Screen::Main, "garage") => {
                self.systems.parts_car.clear();
                self.run_goto(Screen::Garage);
            }
            (Screen::Main, "stats") => self.run_goto(Screen::Stats),
            (Screen::Main, "quit_game") => self.systems.quit = self.systems.can_quit,
            (Screen::Opponents | Screen::Garage | Screen::Stats, "back") => self.run_goto(Screen::Main),
            (Screen::Cars, "back") => self.run_goto(Screen::Opponents),
            (Screen::Parts, "back") if self.systems.part_confirm.is_none() => self.run_goto(self.systems.parts_from),
            (Screen::Opponents, k) => {
                if let Some(id) = k.strip_prefix("opp:").filter(|id| self.opponent_open(id)) {
                    self.systems.run_opponent = id.to_string();
                    self.systems.parts_car = self.owned_ids().pop().unwrap_or_default();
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
            (Screen::Roadmap, "go") => self.run_goto(Screen::Stage),
            (Screen::Finish, "continue") => {
                let next = if self.start_stage_replay() { Screen::Replay } else { Screen::Cleared };
                self.run_goto(next);
            }
            (Screen::Replay, "continue") => {
                self.stop_stage_replay();
                self.run_goto(Screen::Cleared);
            }
            (Screen::Cleared, "continue") => self.run_continue(),
            (Screen::Draft, "run:repair") => {
                self.systems.run_confirm = None;
                self.run_pick(REPAIR);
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
            // A card is only taken once its figures are confirmed.
            (Screen::Draft, k) if k != REPAIR && self.systems.run.as_ref().is_some_and(|r| r.offer.iter().any(|o| o == k)) => {
                self.systems.run_confirm = Some(k.to_string());
                self.run_bump();
            }
            (Screen::Draft, k) => self.run_pick(k),
            (Screen::Failed, "retry") => self.run_retry(),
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

    /// From a finished run back to the main screen.
    fn run_leave(&mut self) {
        self.systems.run_gift_last = self.systems.run_gift.take().unwrap_or_default();
        self.run_restore_car();
        self.run_go_main();
    }

    /// The cars the player's level opened since they had `xp` XP.
    fn opened_since(&self, xp: i64) -> Vec<String> {
        let (from, to) = (self.xp_curve().progress(xp).level, self.run_level().level);
        self.opponents().into_iter().filter(|id| (from + 1..=to).contains(&self.car_level(id))).collect()
    }

    fn open_parts(&mut self, car: &str, from: Screen) {
        if !self.owns(car) {
            return;
        }
        self.systems.parts_car = car.to_string();
        self.systems.parts_from = from;
        self.systems.part_cursor.clear();
        self.systems.part_confirm = None;
        self.run_goto(Screen::Parts);
    }

    fn parts_key(&mut self, key: &str) {
        let car = self.systems.parts_car.clone();
        if let Some(part) = key.strip_prefix("part:") {
            self.systems.part_cursor = part.to_string();
            if self.bought_parts(&car).iter().any(|b| b == part) {
                self.toggle_part(&car, part);
            } else if self.profile.money >= self.part_price(&car, part) {
                self.systems.part_confirm = Some(part.to_string());
            }
        } else if key == "run:buy" {
            if let Some(part) = self.systems.part_confirm.take() {
                self.buy_part(&car, &part);
            }
        } else if key == "run:cancel" || key == "back" {
            self.systems.part_confirm = None;
        } else {
            return;
        }
        self.run_bump();
    }

    fn parts_page(&self, page: &mut RunPage) {
        let car = &self.systems.parts_car;
        let (bought, fitted) = (self.bought_parts(car), self.fitted_parts(car));
        page.list = true;
        page.title = format!("{} parts", self.car_name(car));
        page.header = vec![format!("Slots {} of {}", fitted.len(), self.part_slots()), money(self.profile.money)];
        page.header_roles = vec![Role::Ink, Role::Money];
        let parts = fitting::shop_parts(&self.catalogue, car);
        page.entries = parts
            .iter()
            .map(|p| {
                let e = Entry::new(&format!("part:{p}"), &fitting::part_label(&self.catalogue, p).0).desc(&format!("Drawback: {}", fitting::drawback(&self.catalogue, p)));
                if fitted.contains(p) {
                    e.value("Fitted", Role::Green)
                } else if bought.contains(p) {
                    let full = !self.can_fit(car, p);
                    let e = e.value(if full { "Owned, no free slot" } else { "Owned" }, Role::Ink);
                    if full { e.greyed() } else { e }
                } else {
                    let price = self.part_price(car, p);
                    let e = e.value(&money(price), Role::Money);
                    if price > self.profile.money { e.greyed() } else { e }
                }
            })
            .collect();
        page.selected = parts.iter().position(|p| *p == self.systems.part_cursor).unwrap_or(0);
        page.footer = vec![Entry::new("back", "Back")];
        page.back_key = Some("back".into());
        if let Some(p) = &self.systems.part_confirm {
            let (label, blurb) = fitting::part_label(&self.catalogue, p);
            let body = format!("{} for the {}, {}. {blurb} Drawback: {}.", label, self.car_name(car), money(self.part_price(car, p)), fitting::drawback(&self.catalogue, p).to_lowercase());
            page.confirm = Some(ConfirmSpec { title: format!("Buy {}?", label.to_lowercase()), body, stats: Vec::new(), actions: vec![Action::new("Back", "run:cancel"), Action::new("Buy", "run:buy")], default_index: 1, back_index: 0 });
        }
    }

    pub(crate) fn run_goto(&mut self, s: Screen) {
        self.systems.run_screen = s;
        self.run_bump();
    }

    /// After the pay (and any level-up) screen: the victory screen, or the draft.
    fn run_continue(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        let pool = self.run_pool(&run);
        run.advance(&pool);
        match run.phase {
            Phase::Victory => {
                self.profile.money += run.victory_bonus;
                self.run_finish_stats(&run, true);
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
            // Refitting the car mends it, but only Repair should.
            let lost = self.car.damage.max_hp - self.car.damage.hp;
            self.profile.owned = fitting::with_part(&self.profile.owned, key, 1 + held);
            fitting::apply(self);
            let d = &mut self.car.damage;
            d.hp = (d.max_hp - lost).max(0.0);
        }
        self.systems.run = Some(run);
        self.run_next_stage();
    }

    fn run_next_stage(&mut self) {
        if self.run_build_stage() {
            self.systems.run_screen = Screen::Roadmap;
        } else if let Some(r) = self.systems.run.as_mut() {
            r.quit();
            self.systems.run_screen = Screen::Over;
        }
        self.run_bump();
    }

    /// Drives the failed stage again from its start, on a free retry: the same route, ghost and coins, the car's damage all mended.
    /// Where the car waits: `run_start_behind_ghost_cars` of its own lengths behind the ghost's start, so the race reads at the green light.
    fn behind_ghost(&self, ghost: [f32; 2], dir: [f32; 2]) -> [f32; 2] {
        let back = self.config.f64("run_start_behind_ghost_cars") as f32 * self.half_length * 2.0 / dir[0].hypot(dir[1]).max(1e-6);
        [ghost[0] - dir[0] * back, ghost[1] - dir[1] * back]
    }

    fn run_retry(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        if !run.retry() {
            self.systems.run = Some(run);
            return;
        }
        if let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) {
            let (a, b) = (line[0], line[HEADING_LOOKAHEAD.min(line.len() - 1)]);
            let dir = [b[0] - a[0], b[1] - a[1]];
            let start = self.behind_ghost(run.ghost_line.first().copied().unwrap_or(a), dir);
            self.place_car_facing([start[0] as f64, start[1] as f64], dir);
        }
        self.respawn_mend();
        // The replay shows the attempt that cleared the stage, not the one that failed.
        self.systems.tape = Default::default();
        self.systems.stunt_base = self.systems.stunts.earned;
        self.systems.run = Some(run);
        self.systems.run_screen = Screen::Stage;
        self.run_bump();
    }

    /// Turns down the retry: the run is over.
    fn run_give_up(&mut self) {
        let Some(run) = self.systems.run.take() else { return };
        self.run_finish_stats(&run, false);
        self.systems.run = Some(run);
        self.systems.run_screen = Screen::Over;
        self.run_bump();
    }

    /// The pause menu's Quit run: the run is lost, the money earned stays.
    pub fn run_quit(&mut self) {
        self.lobby_quit();
        let Some(mut run) = self.systems.run.take() else { return };
        run.quit();
        self.run_finish_stats(&run, false);
        self.systems.run = Some(run);
        self.systems.run_screen = Screen::Over;
        self.run_bump();
    }

    /// What the HUD shows during a stage: the delta against the target pace, the metres left and the cut penalty line once there is one; `None` outside driving.
    pub fn run_hud(&self) -> Option<(String, bool, f64, Option<String>)> {
        let r = self.systems.run.as_ref()?;
        (r.phase == Phase::Driving).then(|| (delta_text(r.delta_s()), r.delta_s() <= 0.0, r.left_m(), (r.penalty_s > 0.0).then(|| penalty_text(r.penalty_s))))
    }

    /// Dev mode's F: puts the car on the finish line of the stage being driven, which the next tick clears.
    pub fn dev_finish_stage(&mut self) {
        let Some(run) = self.systems.run.as_mut().filter(|r| r.phase == Phase::Driving) else { return };
        let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) else { return };
        let end = line.len() - 1;
        run.progress = end;
        let (a, b) = (line[end.saturating_sub(HEADING_LOOKAHEAD)], line[end]);
        self.place_car_facing([b[0] as f64, b[1] as f64], [b[0] - a[0], b[1] - a[1]]);
    }

    /// During a stage a reset goes back to the last checkpoint, facing along the route; false outside one.
    pub(crate) fn run_reset_to_checkpoint(&mut self) -> bool {
        let Some(run) = self.systems.run.as_mut().filter(|r| r.phase == Phase::Driving) else { return false };
        let i = run.back_to_checkpoint();
        let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) else { return false };
        let (a, b) = (line[i], line[(i + HEADING_LOOKAHEAD).min(line.len() - 1)]);
        let charge = self.car.drivetrain.engine.nitrous_charge;
        self.place_car_facing([a[0] as f64, a[1] as f64], [b[0] - a[0], b[1] - a[1]]);
        self.car.drivetrain.engine.nitrous_charge = charge;
        true
    }

    /// The countdown's remaining whole seconds while it runs.
    pub fn run_countdown(&self) -> Option<i64> {
        let r = self.systems.run.as_ref()?;
        (r.phase == Phase::Countdown).then(|| r.countdown_s.ceil() as i64)
    }
}

/// The finish screen's line: how far ahead of the ghost the car crossed the line (`margin_s` > 0) or behind it.
pub fn finish_line(margin_s: f64) -> String {
    if margin_s >= 0.0 { format!("Beat the ghost by {margin_s:.2} s") } else { format!("{:.2} s behind the ghost", -margin_s) }
}

/// An opponent's pay line: "£2,000 a stage", or the first and last stage's pay when they differ.
pub fn stage_pay_text(p: &Params, mult: f64) -> String {
    let (first, last) = (p.stage_pay(mult, 0), p.stage_pay(mult, p.stages.saturating_sub(1)));
    if first == last { format!("{} a stage", money(first)) } else { format!("{} to {} a stage", money(first), money(last)) }
}

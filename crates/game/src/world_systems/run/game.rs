//! Ties a `Run` to the game: starting it in a stock car, building each stage on the roads, the per-tick clock, pay, the draft and the screens.

use super::levels::{Curve, Progress};
use super::stage::{self, Graph};
use super::{Params, Phase, Reason, Run, REPAIR};
use crate::fitting;
use crate::pages::common::Entry;
use crate::pages::run::RunPage;
use crate::pages::skills::{Branch, SkillNode, SkillTree, State};
use crate::world_systems::roads;
use crate::Game;
use config::Value as Cv;
use serde_json::{json, Value};

pub mod roam;

const DT: f64 = 1.0 / 60.0;
pub(crate) const STATS_KEY: &str = "run_stats";
/// Profile settings: the perks bought, and the permanent level of each upgrade card.
pub(crate) const PERKS_KEY: &str = "run_perks";
pub(crate) const LEVELS_KEY: &str = "run_part_levels";
/// Profile settings: the XP earned in all (the player's level follows from it) and the skill points not yet spent.
pub(crate) const XP_KEY: &str = "run_xp";
pub(crate) const POINTS_KEY: &str = "run_skill_points";
/// Profile setting: the highest class unlocked by winning a run of the class below (class 1 is always open).
pub(crate) const CLASS_KEY: &str = "run_class_unlocked";
/// Parts taken out of the catalogue and the card that replaced each, for old saves.
const MERGED_PARTS: [(&str, &str); 2] = [("big_turbo", "turbo"), ("abs", "brakes")];
/// Tries at finding a start whose roads allow a route of the asked length.
const START_TRIES: usize = 60;
/// Route samples ahead of the start the car's heading is read from.
const HEADING_LOOKAHEAD: usize = 4;

/// The way a route sets off: from its first point to the one `HEADING_LOOKAHEAD` along.
fn heading(line: &[[f32; 2]]) -> [f32; 2] {
    let b = line[HEADING_LOOKAHEAD.min(line.len() - 1)];
    [b[0] - line[0][0], b[1] - line[0][1]]
}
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
    /// Pick the class a new run is entered in: open classes, and the locked ones greyed.
    Classes,
    Cars,
    Shop,
    Skills,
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
    /// The stage's XP reached a new level: what it gave and which cars it put in the shop.
    LevelUp,
    Draft,
    /// A stage was lost (wrecked or too slow) with a free retry left: retry it or give up.
    Failed,
    Over,
    Victory,
    /// A won run unlocked the next class and gifted its cheapest car: the car spins on show.
    Gift,
    /// Free roam is on and the car is being driven: no screen.
    Roam,
    RoamCars,
    RoamParts,
    RoamMap,
}

/// Lifetime totals kept in the profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub runs: i64,
    pub wins: i64,
    pub stages: i64,
    pub best_stage: i64,
    pub earned: i64,
}

impl Stats {
    fn from_json(v: Option<&Value>) -> Stats {
        let n = |k: &str| v.and_then(|v| v.get(k)).and_then(Value::as_i64).unwrap_or(0);
        Stats { runs: n("runs"), wins: n("wins"), stages: n("stages"), best_stage: n("best_stage"), earned: n("earned") }
    }

    fn to_json(&self) -> Value {
        json!({"runs": self.runs, "wins": self.wins, "stages": self.stages, "best_stage": self.best_stage, "earned": self.earned})
    }
}

fn money(n: i64) -> String {
    ui::number::money(n)
}

/// "1 skill point", "3 skill points".
pub fn points_text(n: i64) -> String {
    format!("{n} skill point{}", if n == 1 { "" } else { "s" })
}

fn time_text(s: f64) -> String {
    let s = s.max(0.0);
    format!("{}:{:04.1}", (s / 60.0) as i64, s % 60.0)
}

/// The delta readout: "-1.2" ahead of the target pace, "+3.4" behind.
pub fn delta_text(delta_s: f64) -> String {
    format!("Target time: {}{:.2}s", if delta_s <= 0.0 { "-" } else { "+" }, delta_s.abs())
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
    g.systems.run.as_ref().filter(|r| matches!(r.phase, Phase::Countdown | Phase::Driving) && !r.ghost_car.is_empty()).map(|r| r.ghost_car.as_str())
}

/// The tyre grip multiplier of the road at `p` (tarmac, gravel and snow), as the player's car gets it: see `Game::set_snow`.
fn road_grip(g: &Game, p: [f32; 2]) -> f32 {
    static DRY: std::sync::OnceLock<config::Config> = std::sync::OnceLock::new();
    let dry = DRY.get_or_init(config::Config::defaults);
    let (x, z) = (p[0] as f64, p[1] as f64);
    let snow = g.streamer.as_ref().map_or(0.0, |s| s.terrain.snow_at(x, z));
    let surface = g.surface.as_ref().map_or([1.0, 0.0], |s| s.surface_at(x, z));
    let mix = |name: &str, snowed: &str| dry.f64(name) + (g.config.f64(snowed) - dry.f64(name)) * snow;
    engine_sim::tire::surface_blend(mix("grass_grip", "snow_grass_grip"), mix("gravel_grip", "snow_gravel_grip"), mix("tarmac_grip", "snow_tarmac_grip"), surface) as f32
}

fn weather_mult(cat: &config::Catalogue, c: &config::Config, weather: &str) -> f64 {
    cat.weather.iter().find(|w| w.get("id").and_then(Cv::as_str) == Some(weather)).and_then(|w| w.get("grip_mult")).and_then(Cv::as_str).map_or(1.0, |k| c.f64(k))
}

/// The class's ghost: a car on the class's ceiling figures (`convergence::ceiling`), with the class's middle car by price for
/// its size, drag, layout and looks; `weather`'s grip. Returns the model id the ghost is drawn as.
pub fn reference_car(cat: &config::Catalogue, c: &config::Config, class: i64, weather: &str) -> (String, super::target::Car) {
    let mut cars: Vec<&Cv> = cat.cars.iter().filter(|s| crate::convergence::class_of(s) == class).collect();
    cars.sort_by_key(|s| s.get("price").and_then(Cv::as_i64).unwrap_or(0));
    let Some(spec) = cars.get(cars.len() / 2) else {
        return (String::new(), super::target::Car { mass_kg: 1200.0, power_w: 80_000.0, drag: 0.4, grip: c.f64("run_sim_grip") * weather_mult(cat, c, weather), driven: 0.5, top_mps: 50.0, roll: c.f64("rolling_resistance") });
    };
    let (id, mut car) = sim_car(cat, c, spec, weather);
    let ceil = crate::convergence::ceiling(cat, c, class, c.f64("run_ceiling_over_best"));
    car.power_w = ceil.w_per_kg * car.mass_kg * c.f64("run_sim_power_frac");
    car.grip = ceil.grip * c.f64("run_sim_grip") * weather_mult(cat, c, weather);
    (id, car)
}

/// Catalogue car `spec` as the speed profile sees it, stock, with `weather`'s grip, and its id.
pub fn sim_car(cat: &config::Catalogue, c: &config::Config, spec: &Cv, weather: &str) -> (String, super::target::Car) {
    let f = |s: &Cv, k: &str, or: f64| s.get(k).and_then(Cv::as_f64).unwrap_or(or);
    let id = spec.get("id").and_then(Cv::as_str).unwrap_or("").to_string();
    let engine = spec.get("engine").and_then(Cv::as_str).and_then(|e| config::Catalogue::by_id(&cat.engines, e));
    let torque = engine.map_or(150.0, |e| f(e, "peak_torque", 150.0));
    let redline = engine.map_or(6000.0, |e| f(e, "redline_rpm", 6000.0));
    let share = engine_sim::engine::peak_power_share(engine.map_or(c.f64("peak_torque_rpm"), |e| f(e, "peak_torque_rpm", c.f64("peak_torque_rpm"))), redline);
    let awd = spec.get("drive_mode").and_then(Cv::as_i64) == Some(1);
    let car = super::target::Car {
        mass_kg: f(spec, "mass", 1200.0),
        power_w: torque * redline * std::f64::consts::TAU / 60.0 * share * c.f64("run_sim_power_frac"),
        drag: c.f64("half_air_density") * f(spec, "cd", c.f64("default_cd")) * f(spec, "frontal_area", 2.0),
        grip: f(spec, "tire_compound", 1.0) * c.f64("run_sim_grip") * weather_mult(cat, c, weather),
        driven: if awd { 1.0 } else { f(spec, "weight_front", 0.5).clamp(0.3, 0.7) },
        top_mps: c.f64("run_sim_top_mps"),
        roll: c.f64("rolling_resistance"),
    };
    (id, car)
}

/// A fielded car (`fitting::field`'s config, its upgrades and development in) as the speed profile sees it, dry.
pub fn sim_fielded(c: &config::Config, cfg: &config::Config) -> super::target::Car {
    let awd = cfg.get("drive_mode").and_then(Cv::as_i64) == Some(1);
    let f = crate::convergence::fielded(cfg);
    super::target::Car {
        mass_kg: cfg.f64("mass"),
        power_w: crate::convergence::power_w(cfg) * c.f64("run_sim_power_frac"),
        drag: cfg.f64("drag_coefficient"),
        grip: f.grip * c.f64("run_sim_grip"),
        driven: if awd { 1.0 } else { cfg.f64("weight_front").clamp(0.3, 0.7) },
        top_mps: c.f64("run_sim_top_mps"),
        roll: cfg.f64("rolling_resistance"),
    }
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
    pub fn run_stats(&self) -> Stats {
        Stats::from_json(self.profile.get_setting(STATS_KEY))
    }

    fn save_stats(&mut self, s: &Stats) {
        self.profile.set_setting(STATS_KEY, s.to_json(), 0.0);
    }

    /// Whether perk `id` is bought.
    pub fn run_has_perk(&self, id: &str) -> bool {
        self.profile.get_setting(PERKS_KEY).and_then(|v| v.get(id)).and_then(Value::as_bool).unwrap_or(false)
    }

    /// The permanent level of upgrade card `key` (0 until one is bought): each card of it starts that much stronger.
    pub fn run_part_level(&self, key: &str) -> i64 {
        self.profile.get_setting(LEVELS_KEY).and_then(|v| v.get(key)).and_then(Value::as_i64).unwrap_or(0)
    }

    fn set_map_setting(&mut self, setting: &str, key: &str, v: Value) {
        let mut m = self.profile.get_setting(setting).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        m[key] = v;
        self.profile.set_setting(setting, m, 0.0);
    }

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

    /// Skill points to spend in the skill tree.
    pub fn skill_points(&self) -> i64 {
        self.profile.get_setting(POINTS_KEY).and_then(Value::as_i64).unwrap_or(0)
    }

    fn set_skill_points(&mut self, n: i64) {
        self.profile.set_setting(POINTS_KEY, json!(n.max(0)), 0.0);
    }

    /// Adds `xp`; each level it crosses gives `run_skill_points_per_level` skill points. Returns the levels gained.
    pub fn add_xp(&mut self, xp: i64) -> i64 {
        let before = self.run_level().level;
        self.profile.set_setting(XP_KEY, json!(self.run_xp() + xp.max(0)), 0.0);
        let gained = self.run_level().level - before;
        if gained > 0 {
            let per = self.config.get("run_skill_points_per_level").and_then(Cv::as_i64).unwrap_or(1);
            self.set_skill_points(self.skill_points() + gained * per);
        }
        gained
    }

    /// How many levels each upgrade card's line has in the skill tree.
    pub(crate) fn level_max(&self) -> i64 {
        self.config.f64("run_level_max") as i64
    }

    /// The skill tree as the page shows it: one line per upgrade card (level 1 before 2 before 3), then the perks.
    pub fn skill_tree(&self) -> SkillTree {
        let points = self.skill_points();
        let state = |owned: bool, open: bool| match (owned, open) {
            (true, _) => State::Owned,
            (false, false) => State::Locked,
            (false, true) if points > 0 => State::Ready,
            _ => State::NoPoints,
        };
        let mut branches: Vec<Branch> = self
            .workshop_cards()
            .into_iter()
            .map(|k| {
                let (label, blurb) = fitting::part_label(&self.catalogue, &k);
                let icon = fitting::part_icon(&self.catalogue, &k);
                let at = self.run_part_level(&k);
                let nodes = (1..=self.level_max())
                    .map(|n| {
                        let gives = self.part_change(&k, &fitting::without_part(&self.profile.owned, &k), &fitting::with_part(&self.profile.owned, &k, n as f64, 1));
                        let desc = if gives.is_empty() { format!("{blurb}: every card starts at level {n}") } else { format!("Every card starts at level {n}: {gives}") };
                        SkillNode { key: format!("level:{k}:{n}"), title: format!("{label} {n}"), desc, icon: icon.clone(), state: state(at >= n, at == n - 1) }
                    })
                    .collect();
                Branch { name: label, icon, nodes }
            })
            .collect();
        for (id, name, blurb) in super::PERKS {
            let node = SkillNode { key: format!("perk:{id}"), title: name.to_string(), desc: blurb.to_string(), icon: "parts".into(), state: state(self.run_has_perk(id), true) };
            branches.push(Branch { name: name.to_string(), icon: "parts".into(), nodes: vec![node] });
        }
        SkillTree { level: self.run_level().level, points, branches }
    }

    /// What fitting part `id` as `after` (rather than `before`) changes on the driven car, as one line ("+50 hp"); the part's
    /// blurb when the change reads as nothing.
    pub fn part_change(&self, id: &str, before: &Value, after: &Value) -> String {
        let line = fitting::change_line(&self.catalogue, &self.authored, &self.config, before, after);
        if line.is_empty() { fitting::part_label(&self.catalogue, id).1 } else { line }
    }

    /// Every card a run can offer in any car, for the skill tree's lines.
    fn workshop_cards(&self) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        for id in self.catalogue_ids() {
            for p in fitting::parts_for(&self.catalogue, &id) {
                if let Some(k) = p.get("id").and_then(Value::as_str).filter(|k| !k.starts_with("tire:") && !k.starts_with("drivetrain:")) {
                    if !keys.iter().any(|x| x == k) {
                        keys.push(k.to_string());
                    }
                }
            }
        }
        keys
    }

    pub(crate) fn run_bump(&mut self) {
        self.systems.run_rev += 1;
    }

    fn run_seed(&self) -> u64 {
        if let Some(fixed) = self.systems.run_seed {
            return fixed;
        }
        let s = self.run_stats();
        (self.tick_no as u64).wrapping_mul(SEED_MIX) ^ (s.runs as u64).wrapping_mul(SEED_MIX).rotate_left(17) ^ (self.profile.money as u64).rotate_left(5) ^ s.earned as u64
    }

    /// A run is being driven (any stage phase).
    pub fn run_active(&self) -> bool {
        self.systems.run.as_ref().is_some_and(|r| matches!(r.phase, Phase::Countdown | Phase::Driving))
    }

    /// A stage is being driven past the green light, so the replay records it.
    pub(crate) fn run_driving(&self) -> bool {
        self.systems.run_screen == Screen::Stage && self.systems.run.as_ref().is_some_and(|r| r.phase == Phase::Driving)
    }

    /// Just past the finish: the car is braked to a stop on its own while the finish screen shows.
    pub(crate) fn run_finishing(&self) -> bool {
        self.systems.run_screen == Screen::Finish
    }

    /// The car is held on the line (countdown, or a screen between stages).
    pub(crate) fn run_held(&self) -> bool {
        self.systems.run.as_ref().is_some_and(|r| r.phase == Phase::Countdown)
    }

    /// Class of car `id` (1 when the catalogue gives none).
    pub fn car_class(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("class")).and_then(Cv::as_i64).unwrap_or(1)
    }

    pub fn car_price(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("price")).and_then(Cv::as_i64).unwrap_or(0)
    }

    /// The player level the shop asks for before it sells the car.
    pub fn car_level(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("level")).and_then(Cv::as_i64).unwrap_or(1)
    }

    /// Whether the shop sells the car to this player, money aside: its class is open and its level reached.
    fn car_unlocked(&self, id: &str) -> bool {
        self.car_class(id) <= self.class_unlocked() && self.car_level(id) <= self.run_level().level
    }

    pub(crate) fn car_name(&self, id: &str) -> String {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("name")).and_then(Cv::as_str).unwrap_or(id).to_string()
    }

    fn owned_ids(&self) -> Vec<String> {
        self.profile.cars.iter().filter_map(|c| c.as_str().or_else(|| c.get("model_id").and_then(Value::as_str)).map(String::from)).collect()
    }

    /// Every catalogue car id with its class, in catalogue order.
    pub fn catalogue_ids(&self) -> Vec<String> {
        self.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(Cv::as_str).map(String::from)).collect()
    }

    /// Every class in the catalogue, lowest first.
    pub fn all_classes(&self) -> Vec<i64> {
        let mut c: Vec<i64> = self.catalogue.cars.iter().map(crate::convergence::class_of).collect();
        c.sort_unstable();
        c.dedup();
        c
    }

    /// The highest class open: class 1, one won run up for each, and never below a class the player already owns a car in
    /// (saves from before classes were locked).
    pub fn class_unlocked(&self) -> i64 {
        let owned = self.owned_ids().iter().map(|id| self.car_class(id)).max().unwrap_or(1);
        self.profile.get_setting(CLASS_KEY).and_then(Value::as_i64).unwrap_or(1).max(owned).max(1)
    }

    /// The classes the player can enter: every one up to the highest unlocked.
    pub fn run_classes(&self) -> Vec<i64> {
        let top = self.class_unlocked();
        self.all_classes().into_iter().filter(|&c| c <= top).collect()
    }

    /// Class `class`'s cheapest car.
    fn cheapest_in(&self, class: i64) -> Option<String> {
        let mut ids: Vec<String> = self.catalogue_ids().into_iter().filter(|id| self.car_class(id) == class).collect();
        ids.sort_by_key(|id| self.car_price(id));
        ids.into_iter().next()
    }

    /// A won run of the highest open class opens the next and gives its cheapest car (if not already owned).
    fn run_unlock_next(&mut self, class: i64) {
        let Some(next) = self.all_classes().into_iter().find(|&c| c > class) else { return };
        if next <= self.class_unlocked() {
            return;
        }
        self.profile.set_setting(CLASS_KEY, json!(next), 0.0);
        if let Some(id) = self.cheapest_in(next) {
            if !self.owned_ids().contains(&id) {
                self.profile.cars.push(json!(id));
            }
            self.systems.run_gift = Some(id);
        }
    }

    /// The level's rally start and finish points: where stages may begin.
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
        self.migrate_merged_parts();
        self.run_go_main();
    }

    /// Saves from before Small and Big turbo became one Turbo card (and ABS came with Big brakes): the skill-tree levels bought for the big one fold into the
    /// turbo's (the higher stays, the other's points come back to spend), and the part leaves any parts list.
    pub fn migrate_merged_parts(&mut self) {
        for (gone, into) in MERGED_PARTS {
            let old = self.run_part_level(gone);
            if old > 0 {
                let now = self.run_part_level(into);
                self.set_map_setting(LEVELS_KEY, into, json!(old.max(now)));
                if let Some(m) = self.profile.get_setting(LEVELS_KEY).cloned().and_then(|mut m| m.as_object_mut().map(|o| { o.remove(gone); Value::Object(o.clone()) })) {
                    self.profile.set_setting(LEVELS_KEY, m, 0.0);
                }
                self.set_skill_points(self.skill_points() + old.min(now));
            }
            if let Some(parts) = self.profile.owned["parts"].as_array_mut() {
                parts.retain(|p| p["id"] != gone);
            }
        }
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

    /// Starts a run in car `id`: a stock car, the first stage on the line.
    pub fn run_start(&mut self, id: &str) -> bool {
        if !self.owned_ids().iter().any(|o| o == id) {
            return false;
        }
        let class = self.car_class(id);
        let params = Params::from_config(&self.config).with_perks(&self.config, |p| self.run_has_perk(p));
        let mut stats = self.run_stats();
        stats.runs += 1;
        self.save_stats(&stats);
        self.systems.run_warn = None;
        fitting::switch_to(self, id);
        self.run_strip_parts();
        self.respawn_mend();
        self.systems.run = Some(Run::new(class, id, self.run_seed(), params));
        if !self.run_build_stage() {
            self.systems.run = None;
            self.run_restore_car();
            return false;
        }
        self.systems.run_screen = Screen::Roadmap;
        self.run_bump();
        true
    }

    /// The stock car: only what the run's cards add.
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
        let starts: Vec<usize> = self.run_points().iter().map(|p| roads.nearest_sample(p[0] as f64, p[1] as f64)).collect();
        if starts.is_empty() || pos.len() < 2 {
            return false;
        }
        let target = run.params.stage_m(run.k) as f32;
        let (clear, tail) = (run.params.clear_m, run.params.tail_m);
        let height: Vec<f32> = pos.iter().map(|p| terrain.bake.height(p[0] as f64, p[1] as f64) as f32).collect();
        let g = Graph { pos: &pos, adj: &adj, height: &height };
        let mut found = None;
        for _ in 0..START_TRIES {
            // Most stages start anywhere on the roads, on a straight; some from a rally's own start or finish.
            let anywhere = run.rng().below(4) != 0;
            let s = if anywhere { run.rng().below(pos.len()) } else { starts[run.rng().below(starts.len())] };
            if let Some(st) = stage::build(&g, s, None, target, clear, tail, run.rng()).filter(|st| !anywhere || stage::starts_straight(&g, st)).filter(|st| st.line.len() > 1 && run.is_new_start(st.line[0], heading(&st.line))) {
                found = Some(st);
                break;
            }
        }
        let Some(stage) = found else {
            eprintln!("rally run: no {target} m stage found in {START_TRIES} tries");
            return false;
        };
        run.starts.push((stage.line[0], heading(&stage.line)));
        let a = stage.line[0];
        let b = stage.line[HEADING_LOOKAHEAD.min(stage.line.len() - 1)];
        let dir = [b[0] - a[0], b[1] - a[1]];
        let back = self.config.f64("run_start_back_m") as f32 / dir[0].hypot(dir[1]).max(1e-6);
        let start = [a[0] - dir[0] * back, a[1] - dir[1] * back];
        self.place_car_facing([start[0] as f64, start[1] as f64], dir);
        self.systems.stunt_base = self.systems.stunts.earned;
        // Each stage starts with straight wheels, fresh dampers and a cool engine; only lost HP carries over.
        self.car.damage.reset_wheel_toe();
        self.car.damage.damper_wear = [0.0; 4];
        self.car.damage.engine_temp = 0.0;
        let h: Vec<f32> = stage.ids.iter().map(|&i| height[i]).collect();
        let (ghost, mut car) = self.run_reference(run.class, run.params.weather_for(run.k));
        let effort = run.params.effort(run.class, run.k);
        car.grip *= effort;
        car.power_w *= effort;
        let c = &self.config;
        let line = super::target::Line { margin_m: c.f64("run_line_margin_m") as f32, iters: c.f64("run_line_iters") as usize, shortness: c.f64("run_line_shortness") as f32 };
        let widths: Vec<f32> = stage.ids.iter().map(|&i| roads.sw.get(i).copied().unwrap_or(0.0)).collect();
        // The ghost sets off from where the car waits, behind the line.
        let raced: Vec<[f32; 2]> = std::iter::once(start).chain(super::target::racing_line(&stage.line, &widths, line)).collect();
        run.shown_line = super::target::racing_line(&stage.line, &widths, super::target::Line { margin_m: c.f64("run_draw_line_margin_m") as f32, ..line });
        let grip: Vec<f32> = raced.iter().map(|&p| road_grip(self, p)).collect();
        let raced_h: Vec<f32> = h.first().copied().into_iter().chain(h.iter().copied()).collect();
        let pace = super::target::times(&raced, &raced_h, &grip, &car);
        run.brake_limit = match config::Catalogue::by_id(&self.catalogue.cars, &run.car) {
            Some(spec) => {
                let mut own = self.sim_car(spec, run.params.weather_for(run.k)).1;
                own.grip *= self.config.f64("run_draw_brake_grip");
                super::target::limits(&run.shown_line, &h, &run.shown_line.iter().map(|&p| road_grip(self, p)).collect::<Vec<_>>(), &own)
            }
            None => Vec::new(),
        };
        run.ghost_car = ghost;
        run.ghost_line = raced;
        run.ghost_grip = car.grip;
        self.set_tapes(&stage);
        self.systems.forced_weather = run.params.weather_for(run.k).to_string();
        let coins = super::target::bend_coins(&stage.line, &widths, &run.ghost_line[1..], self.config.f64("run_coin_bend_radius_m"), run.params.coin_gap_m as f32, self.config.f64("run_coin_edge_m") as f32, self.config.f64("run_coin_line_clear_m") as f32);
        run.begin_stage(stage, pace);
        run.set_coins(coins);
        true
    }

    /// The car that sets class `class`'s pace, with `weather`'s grip, and the model the ghost shows.
    fn run_reference(&self, class: i64, weather: &str) -> (String, super::target::Car) {
        reference_car(&self.catalogue, &self.config, class, weather)
    }

    /// Car `spec` as the speed profile sees it, stock, with `weather`'s grip, and its id.
    fn sim_car(&self, spec: &Cv, weather: &str) -> (String, super::target::Car) {
        sim_car(&self.catalogue, &self.config, spec, weather)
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
        let Some(level) = self.level.as_ref() else { return Vec::new() };
        let seeds: Vec<i64> = level.lines.iter().map(|l| l.0).collect();
        let n = stage.line.len();
        let at = |i: usize, j: usize, end: &str| {
            let (a, b) = (stage.line[i], stage.line[j]);
            let seed = crate::world_systems::rallies::variant_for(&format!("{:?}", stage.line[0]), end, &seeds)?;
            Some((seed, a[0] as f64, a[1] as f64, ((a[0] - b[0]) as f64).atan2((a[1] - b[1]) as f64)))
        };
        if n < 2 {
            return Vec::new();
        }
        [at(0, HEADING_LOOKAHEAD.min(n - 1), "start"), at(n - 1, n - 1 - HEADING_LOOKAHEAD.min(n - 1), "finish")].into_iter().flatten().collect()
    }

    /// The tape, lines and crowds of the stage are gone.
    fn clear_tapes(&mut self) {
        self.systems.run_tapes.clear();
        self.show_lines(&[]);
        if let Some(s) = self.spectators.as_mut() {
            s.set_extra(vec![], &mut self.world);
        }
    }

    /// The part keys a card draw may offer: every boost and drivetrain kit the car can take, never tyres, kits already
    /// fitted, or a card that would change nothing (a Lightweight already at the weight floor).
    pub fn run_pool(&self, run: &Run) -> Vec<String> {
        let owned = &self.profile.owned;
        fitting::parts_for(&self.catalogue, &run.car)
            .iter()
            .filter_map(|p| p.get("id").and_then(Value::as_str))
            .filter(|id| !id.starts_with("tire:"))
            .filter(|id| !(id.starts_with("drivetrain:") && run.held(id) > 0))
            .filter(|id| {
                let at = run.held(id) + self.run_part_level(id);
                !fitting::change_line(&self.catalogue, &self.authored, &self.config, owned, &fitting::with_part(owned, id, at as f64, run.held(id) + 1)).is_empty()
            })
            .map(String::from)
            .collect()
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
        match run.phase {
            Phase::Cleared => {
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
            Screen::Main => {
                page.title = "Rally".into();
                let classes = self.run_classes().iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", ");
                let points = self.skill_points();
                page.header = vec![format!("{}   Level {}", money(self.profile.money), self.run_level().level), format!("Classes open: {classes}")];
                let mut skills = Entry::new("skills", "Skill tree").icon("tune").desc("Perks and stronger upgrade cards");
                if points > 0 {
                    skills.extra = points_text(points);
                }
                page.entries = vec![
                    Entry::new("start", "New run").icon("new_run").desc("Pick a car and drive the stages"),
                    Entry::new("shop", "Car shop").icon("shop").desc("Buy a car to open its class"),
                    skills,
                    Entry::new("roam", "Free roam").icon("car").desc("Drive anywhere in any car with any upgrade"),
                    Entry::new("stats", "Stats").icon("stats"),
                    Entry::new("settings", "Settings").icon("settings"),
                ];
                if self.systems.can_quit {
                    page.entries.push(Entry::new("quit_game", "Quit game").icon("quit"));
                }
            }
            Screen::Classes => {
                page.title = "Pick a class".into();
                page.header = vec!["Win a run to open the next class".into()];
                let top = self.class_unlocked();
                let params = Params::from_config(&self.config);
                page.entries = self
                    .all_classes()
                    .into_iter()
                    .map(|c| {
                        let mut e = Entry::new(&format!("class:{c}"), &format!("Class {c}")).icon("new_run");
                        let pay = stage_pay_text(&params, c);
                        if let Some(id) = self.cheapest_in(c) {
                            e = e.car(&id);
                        }
                        if c > top {
                            e.greyed = true;
                            e.extra = format!("Win class {} to open", c - 1);
                            e = e.desc(&pay);
                        } else {
                            let n = owned.iter().filter(|id| self.car_class(id) == c).count();
                            e = e.desc(&format!("{pay}. {n} car{} of yours", if n == 1 { "" } else { "s" }));
                        }
                        e
                    })
                    .collect();
                page.back_key = Some("back".into());
            }
            Screen::Cars => {
                page.title = format!("Class {}: pick a car", self.systems.run_class);
                page.header = vec!["Buy more in the car shop".into()];
                page.entries = owned.iter().filter(|id| self.car_class(id) == self.systems.run_class).map(|id| Entry::new(&format!("car:{id}"), &self.car_name(id)).sub(&format!("Class {}", self.car_class(id))).car(id)).collect();
                page.back_key = Some("back".into());
            }
            Screen::Shop => {
                page.title = "Car shop".into();
                page.header = vec![money(self.profile.money)];
                let mut cars = self.catalogue_ids();
                cars.sort_by_key(|id| (self.car_class(id), self.car_price(id)));
                page.entries = cars
                    .iter()
                    .map(|id| {
                        let price = self.car_price(id);
                        let mine = owned.contains(id);
                        let mut e = Entry::new(&format!("buy:{id}"), &self.car_name(id)).sub(&format!("Class {}", self.car_class(id))).car(id);
                        let level = self.car_level(id);
                        e.extra = if mine { "Owned".into() } else if level > self.run_level().level { format!("Level {level}") } else if !self.car_unlocked(id) { "Class locked".into() } else { money(price) };
                        e.greyed = !mine && (!self.car_unlocked(id) || price > self.profile.money);
                        e
                    })
                    .collect();
                page.back_key = Some("back".into());
            }
            Screen::Skills => {
                page.title = "Skill tree".into();
                page.skills = Some(self.skill_tree());
                page.back_key = Some("back".into());
            }
            Screen::Stats => {
                let s = self.run_stats();
                page.title = "Stats".into();
                page.header = vec![format!("Runs {}   Wins {}", s.runs, s.wins), format!("Stages cleared {}   Best run {}", s.stages, s.best_stage), format!("Earned {}", money(s.earned))];
                page.entries = vec![Entry::new("back", "Back").icon("stats")];
                page.back_key = Some("back".into());
            }
            Screen::Roadmap => {
                let run = self.systems.run.as_ref()?;
                page.roadmap = Some(crate::pages::roadmap::Roadmap { stages: run.params.stages, done: run.k, retries: run.retries_left });
                page.entries = vec![Entry::new("go", &format!("Start stage {}", run.k + 1)).icon("resume_run")];
            }
            Screen::Finish => {
                let run = self.systems.run.as_ref()?;
                page.replay = true;
                page.header = vec![finish_line(run.target_s - run.elapsed_s)];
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
                    time: format!("Time {}   Target {}", time_text(run.elapsed_s), time_text(run.target_s)),
                    lines: vec![("Stage pay", run.pay.stage), ("Speed bonus", run.pay.fast), ("Coins", run.pay.coins), ("Stunts", run.pay.stunts)],
                    purse: self.profile.money,
                    xp: Some(crate::pages::results::XpGain { from: run.xp_from, gained: run.pay.total(), curve: self.xp_curve(), points_per_level: self.config.get("run_skill_points_per_level").and_then(Cv::as_i64).unwrap_or(1) }),
                });
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
            }
            Screen::LevelUp => {
                let run = self.systems.run.as_ref()?;
                let (from, to) = (self.xp_curve().progress(run.xp_from).level, self.run_level().level);
                let per_level = self.config.get("run_skill_points_per_level").and_then(Cv::as_i64).unwrap_or(1);
                let mut cars = self.catalogue_ids();
                cars.retain(|id| (from + 1..=to).contains(&self.car_level(id)));
                page.title = format!("Level {to}!");
                page.header = vec![format!("+{}", points_text((to - from) * per_level))];
                if !cars.is_empty() {
                    page.header.push("New in the car shop".into());
                }
                page.entries = cars
                    .iter()
                    .map(|id| {
                        let class = self.car_class(id);
                        let mut e = Entry::new(&format!("new:{id}"), &self.car_name(id)).sub(&format!("Class {class}")).car(id);
                        e.greyed = class > self.class_unlocked();
                        e.extra = if owned.contains(id) { "Owned".into() } else if e.greyed { "Class locked".into() } else { money(self.car_price(id)) };
                        e
                    })
                    .collect();
                page.entries.push(Entry::new("continue", "Continue").icon("resume_run"));
                page.selected = page.entries.len() - 1;
            }
            Screen::Draft => {
                let run = self.systems.run.as_ref()?;
                page.title = format!("Stage {} done: pick one", run.k + 1);
                page.header = vec!["Upgrades last for this run".into()];
                page.entries = run
                    .offer
                    .iter()
                    .map(|k| {
                        if k == REPAIR {
                            Entry::new(k, "Repair").icon("reset_road").desc("Fully repair the car")
                        } else {
                            let (label, _) = fitting::part_label(&self.catalogue, k);
                            let at = run.held(k) + self.run_part_level(k);
                            let owned = &self.profile.owned;
                            let mut e = Entry::new(k, &label).icon(&fitting::part_icon(&self.catalogue, k)).desc(&self.part_change(k, owned, &fitting::with_part(owned, k, at as f64, run.held(k) + 1)));
                            if at > 0 {
                                e.extra = format!("Level {} -> {}", at, at + 1);
                            }
                            e
                        }
                    })
                    .collect();
                if let Some(k) = &self.systems.run_warn {
                    let (label, _) = fitting::part_label(&self.catalogue, k);
                    page.confirm = Some(crate::pages::confirm::ConfirmSpec {
                        title: "Radiator damaged".into(),
                        body: "Are you sure you don't want to repair? With a damaged radiator the engine may overheat before the end of the next stage.".into(),
                        actions: vec![crate::pages::confirm::Action::new("Repair", "run:repair"), crate::pages::confirm::Action::new(&format!("Take {label}"), "run:take"), crate::pages::confirm::Action::new("Back", "run:cancel")],
                        default_index: 0,
                        back_index: 2,
                    });
                }
            }
            Screen::Failed => {
                let run = self.systems.run.as_ref()?;
                page.title = format!("Stage {} failed", run.k + 1);
                let why = if run.phase == Phase::Over(Reason::Wrecked) { "Wrecked".to_string() } else { format!("Too slow: {}   Target {}", time_text(run.elapsed_s), time_text(run.target_s)) };
                page.header = vec![why, format!("Free retries left {} of {}", run.retries_left, run.params.retries)];
                let mut retry = Entry::new("retry", "Retry stage").icon("reset_road").desc("Drive this stage again, the car fully repaired");
                retry.extra = format!("{} left", run.retries_left);
                page.entries = vec![retry, Entry::new("give_up", "Give up").icon("quit").desc("End the run here")];
            }
            Screen::Over | Screen::Victory => {
                let run = self.systems.run.as_ref()?;
                let won = self.systems.run_screen == Screen::Victory;
                page.title = if won { "Victory".into() } else { "Run over".into() };
                let why = match run.phase {
                    Phase::Over(Reason::TooSlow) => "Too slow",
                    Phase::Over(Reason::Wrecked) => "Wrecked",
                    Phase::Over(Reason::Quit) => "You quit",
                    _ => "All stages cleared",
                };
                page.header = vec![why.to_string(), format!("Stages cleared {} of {}", run.k + won as usize, run.params.stages), format!("Earned {}", money(run.earned)), format!("Money {}", money(self.profile.money))];
                page.entries = match self.systems.run_gift.as_ref().filter(|_| won) {
                    Some(_) => vec![Entry::new("gift", "Claim your prize").icon("car")],
                    None => vec![Entry::new("menu", "Main menu").icon("car")],
                };
            }
            Screen::Gift => {
                let id = self.systems.run_gift.as_ref()?;
                page.gift = Some(crate::pages::gift::Gift { class: self.car_class(id), car: id.clone(), name: self.car_name(id) });
                page.entries = vec![Entry::new("menu", "Main menu").icon("car")];
            }
        }
        Some(page)
    }

    /// A card on a run screen was pressed.
    pub fn run_key(&mut self, key: &str) {
        if self.roaming() {
            return self.roam_key(key);
        }
        match (self.systems.run_screen, key) {
            (Screen::Main, "roam") => self.roam_start(),
            (Screen::Main, "start") => self.run_goto(Screen::Classes),
            (Screen::Classes, "back") => self.run_goto(Screen::Main),
            (Screen::Cars, "back") => self.run_goto(Screen::Classes),
            (Screen::Classes, k) => {
                if let Some(c) = k.strip_prefix("class:").and_then(|c| c.parse::<i64>().ok()).filter(|&c| c <= self.class_unlocked()) {
                    self.systems.run_class = c;
                    self.run_goto(Screen::Cars);
                }
            }
            (Screen::Main, "shop") => self.run_goto(Screen::Shop),
            (Screen::Main, "stats") => self.run_goto(Screen::Stats),
            (Screen::Main, "skills") => self.run_goto(Screen::Skills),
            (Screen::Main, "quit_game") => self.systems.quit = self.systems.can_quit,
            (Screen::Shop | Screen::Skills | Screen::Stats, "back") => self.run_goto(Screen::Main),
            (Screen::Skills, k) => {
                let k = k.to_string();
                self.run_skill_buy(&k);
                self.run_bump();
            }
            (Screen::Cars, k) => {
                if let Some(id) = k.strip_prefix("car:").filter(|id| self.car_class(id) == self.systems.run_class) {
                    let id = id.to_string();
                    self.run_start(&id);
                }
            }
            (Screen::Shop, k) => {
                if let Some(id) = k.strip_prefix("buy:") {
                    let price = self.car_price(id);
                    if self.profile.money >= price && self.car_unlocked(id) && !self.owned_ids().iter().any(|o| o == id) {
                        self.profile.money -= price;
                        self.profile.cars.push(json!(id));
                    }
                    self.run_bump();
                }
            }
            (Screen::Roadmap, "go") => self.run_goto(Screen::Stage),
            (Screen::Finish, "continue") => {
                let next = if self.start_stage_replay() { Screen::Replay } else { Screen::Cleared };
                self.run_goto(next);
            }
            (Screen::Replay, "continue") => {
                self.stop_stage_replay();
                self.run_goto(Screen::Cleared);
            }
            (Screen::Cleared, "continue") => {
                let levelled = self.systems.run.as_ref().is_some_and(|r| self.xp_curve().progress(r.xp_from).level < self.run_level().level);
                if levelled {
                    self.run_goto(Screen::LevelUp);
                } else {
                    self.run_continue();
                }
            }
            (Screen::LevelUp, "continue") => self.run_continue(),
            (Screen::Draft, "run:repair") => {
                self.systems.run_warn = None;
                self.run_pick(REPAIR);
            }
            (Screen::Draft, "run:take") => {
                if let Some(k) = self.systems.run_warn.take() {
                    self.run_pick(&k);
                }
            }
            (Screen::Draft, "run:cancel") => {
                self.systems.run_warn = None;
                self.run_bump();
            }
            // With the radiator broken, a card over Repair asks first: the engine may cook before the next finish.
            (Screen::Draft, k) if k != REPAIR && self.car.damage.cooling_broken && self.systems.run.as_ref().is_some_and(|r| r.offer.iter().any(|o| o == k)) => {
                self.systems.run_warn = Some(k.to_string());
                self.run_bump();
            }
            (Screen::Draft, k) => self.run_pick(k),
            (Screen::Failed, "retry") => self.run_retry(),
            (Screen::Failed, "give_up") => self.run_give_up(),
            (Screen::Victory, "gift") if self.systems.run_gift.is_some() => self.run_goto(Screen::Gift),
            (Screen::Over | Screen::Victory | Screen::Gift, "menu") => {
                self.systems.run_gift = None;
                self.run_restore_car();
                self.run_go_main();
            }
            _ => {}
        }
    }

    /// Spends a skill point on perk `perk:<id>` or on level `n` of card `level:<key>:<n>`, if a point is left and the level before it is owned.
    pub fn run_skill_buy(&mut self, key: &str) -> bool {
        if self.skill_points() < 1 {
            return false;
        }
        if let Some(id) = key.strip_prefix("perk:") {
            if !super::PERKS.iter().any(|p| p.0 == id) || self.run_has_perk(id) {
                return false;
            }
            self.set_map_setting(PERKS_KEY, id, json!(true));
        } else if let Some((k, n)) = key.strip_prefix("level:").and_then(|r| r.rsplit_once(':')) {
            let Ok(n) = n.parse::<i64>() else { return false };
            if n != self.run_part_level(k) + 1 || n > self.level_max() || !self.workshop_cards().iter().any(|c| c == k) {
                return false;
            }
            self.set_map_setting(LEVELS_KEY, k, json!(n));
        } else {
            return false;
        }
        self.set_skill_points(self.skill_points() - 1);
        true
    }

    pub(crate) fn run_goto(&mut self, s: Screen) {
        self.systems.run_screen = s;
        self.run_bump();
    }

    /// After the pay (and any level-up) screen: the victory screen, or the draft.
    fn run_continue(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        let pool = self.run_pool(&run);
        let cat = &self.catalogue;
        run.advance(&pool, &|k| fitting::is_pace_card(cat, k));
        match run.phase {
            Phase::Victory => {
                self.profile.money += run.victory_bonus;
                self.run_finish_stats(&run, true);
                self.run_unlock_next(run.class);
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
        // Every cleared stage develops the car a little towards its class ceiling, whatever card is taken (`convergence::develop`).
        self.profile.owned["develop"] = json!(run.k);
        if key == REPAIR {
            fitting::apply(self);
            self.car.damage.repair();
            self.car.damage.engine_temp = 0.0;
        } else {
            // Refitting the car mends it, but only Repair should.
            let lost = self.car.damage.max_hp - self.car.damage.hp;
            self.run_give_part(key, held);
            let d = &mut self.car.damage;
            d.hp = (d.max_hp - lost).max(0.0);
        }
        self.systems.run = Some(run);
        self.run_next_stage();
    }

    /// Fits card `id` at level `held` (1 is the first copy): a second copy is the same part one level stronger.
    fn run_give_part(&mut self, id: &str, held: i64) {
        let level = (held - 1 + self.run_part_level(id)) as f64;
        let at = self.profile.owned["parts"].as_array().and_then(|a| a.iter().position(|p| p["id"] == id));
        match at {
            Some(i) => {
                self.profile.owned["parts"][i]["level"] = json!(level);
                self.profile.owned["parts"][i]["copies"] = json!(held);
                fitting::apply(self);
            }
            None => {
                fitting::got_part(self, id);
                if let Some(p) = self.profile.owned["parts"].as_array_mut().and_then(|a| a.iter_mut().find(|p| p["id"] == id)) {
                    p["level"] = json!(level);
                    p["copies"] = json!(held);
                }
                fitting::apply(self);
            }
        }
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
    fn run_retry(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        if !run.retry() {
            self.systems.run = Some(run);
            return;
        }
        if let Some(line) = run.stage.as_ref().map(|s| s.line.clone()) {
            let (a, b) = (line[0], line[HEADING_LOOKAHEAD.min(line.len() - 1)]);
            let start = run.ghost_line.first().copied().unwrap_or(a);
            self.place_car_facing([start[0] as f64, start[1] as f64], [b[0] - a[0], b[1] - a[1]]);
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
        let Some(mut run) = self.systems.run.take() else { return };
        run.quit();
        self.run_finish_stats(&run, false);
        self.systems.run = Some(run);
        self.systems.run_screen = Screen::Over;
        self.run_bump();
    }

    /// What the HUD shows during a stage: the delta against the target pace and the metres left; `None` outside driving.
    pub fn run_hud(&self) -> Option<(String, bool, f64)> {
        let r = self.systems.run.as_ref()?;
        (r.phase == Phase::Driving).then(|| (delta_text(r.delta_s()), r.delta_s() <= 0.0, r.left_m()))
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

/// The class screen's pay line: "£2,000 a stage", or the first and last stage's pay when they differ.
pub fn stage_pay_text(p: &Params, class: i64) -> String {
    let (first, last) = (p.stage_pay(class, 0), p.stage_pay(class, p.stages.saturating_sub(1)));
    if first == last { format!("{} a stage", money(first)) } else { format!("{} to {} a stage", money(first), money(last)) }
}

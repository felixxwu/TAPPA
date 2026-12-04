//! Ties a `Run` to the game: starting it in a stock car, building each stage on the roads, the per-tick clock, pay, the draft and the screens.

use super::stage::{self, Graph};
use super::{Params, Phase, Reason, Run, REPAIR};
use crate::fitting;
use crate::pages::common::Entry;
use crate::pages::run::RunPage;
use crate::world_systems::deliveries;
use crate::Game;
use config::Value as Cv;
use serde_json::{json, Value};

const DT: f64 = 1.0 / 60.0;
const STATS_KEY: &str = "run_stats";
/// Tries at finding a start whose roads allow a route of the asked length.
const START_TRIES: usize = 60;
/// Route samples ahead of the start the car's heading is read from.
const HEADING_LOOKAHEAD: usize = 4;
/// How far the tape hangs above the ground.
const TAPE_RISE_M: f32 = 1.0;
const SEED_MIX: u64 = 0x9E37_79B9_7F4A_7C15;

/// Which screen the run menus show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Main,
    Cars,
    Shop,
    Stats,
    /// A stage is on: no screen.
    Stage,
    Cleared,
    Draft,
    Over,
    Victory,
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
    format!("\u{a3}{n}")
}

fn time_text(s: f64) -> String {
    let s = s.max(0.0);
    format!("{}:{:04.1}", (s / 60.0) as i64, s % 60.0)
}

/// The delta readout: "-1.2" ahead of the target pace, "+3.4" behind.
pub fn delta_text(delta_s: f64) -> String {
    format!("{}{:.1}s", if delta_s <= 0.0 { "-" } else { "+" }, delta_s.abs())
}

/// The stage's tapes as pairs of 3D ground points, a metre up from the ground.
pub fn tape_points(g: &Game) -> Vec<[[f32; 3]; 2]> {
    let at = |p: [f32; 2]| [p[0], g.ground_height(p[0] as f64, p[1] as f64) as f32 + TAPE_RISE_M, p[1]];
    g.systems.run_tapes.iter().map(|t| [at(t.a), at(t.b)]).collect()
}

impl Game {
    pub fn run_stats(&self) -> Stats {
        Stats::from_json(self.profile.get_setting(STATS_KEY))
    }

    fn save_stats(&mut self, s: &Stats) {
        self.profile.set_setting(STATS_KEY, s.to_json(), 0.0);
    }

    fn run_bump(&mut self) {
        self.systems.run_rev += 1;
    }

    fn run_seed(&self) -> u64 {
        let s = self.run_stats();
        (self.tick_no as u64).wrapping_mul(SEED_MIX) ^ (s.runs as u64).wrapping_mul(SEED_MIX).rotate_left(17) ^ (self.profile.money as u64).rotate_left(5) ^ s.earned as u64
    }

    /// A run is being driven (any stage phase).
    pub fn run_active(&self) -> bool {
        self.systems.run.as_ref().is_some_and(|r| matches!(r.phase, Phase::Countdown | Phase::Driving))
    }

    /// The car is held on the line (countdown, or a screen between stages).
    pub(crate) fn run_held(&self) -> bool {
        self.systems.run.as_ref().is_some_and(|r| r.phase == Phase::Countdown)
    }

    /// Class of car `id` (1 when the catalogue gives none).
    pub fn car_class(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("class")).and_then(Cv::as_i64).unwrap_or(1)
    }

    fn car_price(&self, id: &str) -> i64 {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("price")).and_then(Cv::as_i64).unwrap_or(0)
    }

    fn car_name(&self, id: &str) -> String {
        config::Catalogue::by_id(&self.catalogue.cars, id).and_then(|c| c.get("name")).and_then(Cv::as_str).unwrap_or(id).to_string()
    }

    fn owned_ids(&self) -> Vec<String> {
        self.profile.cars.iter().filter_map(|c| c.as_str().or_else(|| c.get("model_id").and_then(Value::as_str)).map(String::from)).collect()
    }

    /// Every catalogue car id with its class, in catalogue order.
    fn catalogue_ids(&self) -> Vec<String> {
        self.catalogue.cars.iter().filter_map(|c| c.get("id").and_then(Cv::as_str).map(String::from)).collect()
    }

    /// The classes the player can enter: those with an owned car.
    pub fn run_classes(&self) -> Vec<i64> {
        let mut c: Vec<i64> = self.owned_ids().iter().map(|id| self.car_class(id)).collect();
        c.sort_unstable();
        c.dedup();
        c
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
        self.run_go_main();
    }

    /// Back to the main screen: the run is cleared, the car is mended and put at a random scenic start line.
    fn run_go_main(&mut self) {
        let was_run = self.systems.run.take().is_some();
        self.clear_tapes();
        self.systems.forced_weather.clear();
        self.systems.run_screen = Screen::Main;
        self.systems.knocked = 0;
        self.systems.run_knocked = 0;
        if was_run || self.systems.run_scenic.is_none() {
            self.run_scenic();
        }
        self.run_bump();
    }

    /// The car's own parts and look again, as the garage has them, mended.
    fn run_restore_car(&mut self) {
        let id = fitting::car_id(self);
        if !id.is_empty() {
            fitting::switch_to(self, &id);
        }
        self.respawn_mend();
    }

    fn respawn_mend(&mut self) {
        self.systems.wrecked = false;
        self.car.drivetrain.engine.killed = false;
        self.car.damage.repair();
        self.car.damage.engine_temp = 0.0;
    }

    /// A random rally start as the menu's backdrop: the car is parked there.
    fn run_scenic(&mut self) {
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
        let params = Params::from_config(&self.config);
        let mut stats = self.run_stats();
        stats.runs += 1;
        self.save_stats(&stats);
        fitting::switch_to(self, id);
        self.run_strip_parts();
        self.respawn_mend();
        self.systems.run = Some(Run::new(class, id, self.run_seed(), params));
        if !self.run_build_stage() {
            self.systems.run = None;
            self.run_restore_car();
            return false;
        }
        self.systems.run_screen = Screen::Stage;
        self.run_bump();
        true
    }

    /// The stock car: only what the run's cards add.
    fn run_strip_parts(&mut self) {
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
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return false };
        let roads = &terrain.bake.roads;
        let adj = self.systems.graph.get_or_insert_with(|| deliveries::graph(roads)).clone();
        let pos: Vec<[f32; 2]> = roads.sx.iter().zip(&roads.sz).map(|(x, z)| [*x, *z]).collect();
        let starts: Vec<usize> = self.run_points().iter().map(|p| roads.nearest_sample(p[0] as f64, p[1] as f64)).collect();
        if starts.is_empty() || pos.len() < 2 {
            return false;
        }
        let target = run.params.stage_m(run.k) as f32;
        let (clear, tail) = (run.params.clear_m, run.params.tail_m);
        let g = Graph { pos: &pos, adj: &adj };
        let mut found = None;
        for _ in 0..START_TRIES {
            let s = starts[run.rng().below(starts.len())];
            if let Some(st) = stage::build(&g, s, None, target, clear, tail, run.rng()) {
                found = Some(st);
                break;
            }
        }
        let Some(stage) = found else { return false };
        let a = stage.line[0];
        let b = stage.line[HEADING_LOOKAHEAD.min(stage.line.len() - 1)];
        self.place_car_facing([a[0] as f64, a[1] as f64], [b[0] - a[0], b[1] - a[1]]);
        self.systems.stunt_base = self.systems.stunts.earned;
        self.systems.run_knocked = 0;
        self.set_tapes(&stage);
        self.systems.forced_weather = run.params.weather_for(run.k).to_string();
        run.begin_stage(stage);
        true
    }

    /// Tape across every road the route leaves untaken, with a crowd behind each; the crowd is the level's extra spectator groups.
    fn set_tapes(&mut self, stage: &stage::Stage) {
        let c = &self.config;
        let tapes = stage::tapes(&stage.exits, c.f64("run_tape_offset_m") as f32, c.f64("run_tape_half_m") as f32, c.f64("run_tape_crowd_behind_m") as f32);
        let groups = tapes.iter().map(|t| crate::spectators::GroupDef { x: t.crowd[0] as f64, z: t.crowd[1] as f64, r: crate::world_systems::rallies::CROWD_R, n: crate::world_systems::rallies::CROWD_N }).collect();
        self.systems.run_tapes = tapes;
        if let Some(s) = self.spectators.as_mut() {
            s.set_extra(groups, &mut self.world);
        }
    }

    /// The tape and crowd of the stage are gone.
    fn clear_tapes(&mut self) {
        self.systems.run_tapes.clear();
        if let Some(s) = self.spectators.as_mut() {
            s.set_extra(vec![], &mut self.world);
        }
    }

    /// The part keys a card draw may offer: every boost and drivetrain kit the car can take, never tyres or kits already fitted.
    fn run_pool(&self, run: &Run) -> Vec<String> {
        fitting::parts_for(&self.catalogue, &run.car)
            .iter()
            .filter_map(|p| p.get("id").and_then(Value::as_str))
            .filter(|id| !id.starts_with("tire:"))
            .filter(|id| !((id.starts_with("drivetrain:") || *id == "abs") && run.held(id) > 0))
            .map(String::from)
            .collect()
    }

    /// One game tick of the run: clock, progress, penalties, and the end of a stage.
    pub(crate) fn tick_run(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        let hits = std::mem::take(&mut self.systems.run_knocked);
        let t = self.car.vehicle.transform.origin;
        let stunts = self.systems.stunts.earned - self.systems.stunt_base;
        let wrecked = self.systems.wrecked;
        let was = run.phase;
        if run.tick(DT, [t.x, t.z], wrecked, hits, stunts) && run.phase != was {
            self.run_phase_changed(&mut run);
        }
        self.systems.run = Some(run);
    }

    fn run_phase_changed(&mut self, run: &mut Run) {
        match run.phase {
            Phase::Cleared => {
                self.profile.money += run.pay.stage + run.pay.fast;
                self.systems.run_screen = Screen::Cleared;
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
        let mut page = RunPage::default();
        match self.systems.run_screen {
            Screen::Stage => return None,
            Screen::Main => {
                page.title = "Rally".into();
                let classes = self.run_classes().iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", ");
                page.header = vec![money(self.profile.money), format!("Classes open: {classes}")];
                page.entries = vec![
                    Entry::new("start", "New run").icon("new_run").desc("Pick a car and drive the stages"),
                    Entry::new("shop", "Car shop").icon("shop").desc("Buy a car to open its class"),
                    Entry::new("stats", "Stats").icon("stats"),
                    Entry::new("settings", "Settings").icon("settings"),
                ];
            }
            Screen::Cars => {
                page.title = "Pick a car".into();
                page.header = vec!["A run is entered in your car's class".into()];
                page.entries = owned.iter().map(|id| Entry::new(&format!("car:{id}"), &self.car_name(id)).sub(&format!("Class {}", self.car_class(id))).car(id)).collect();
                page.back_key = Some("back".into());
            }
            Screen::Shop => {
                page.title = "Car shop".into();
                page.header = vec![money(self.profile.money)];
                page.entries = self
                    .catalogue_ids()
                    .iter()
                    .filter(|id| !owned.contains(id))
                    .map(|id| {
                        let price = self.car_price(id);
                        let mut e = Entry::new(&format!("buy:{id}"), &self.car_name(id)).sub(&format!("Class {}", self.car_class(id))).car(id);
                        e.extra = money(price);
                        e.greyed = price > self.profile.money;
                        e
                    })
                    .collect();
                if page.entries.is_empty() {
                    page.entries = vec![Entry::new("back", "Everything owned").icon("generic")];
                }
                page.back_key = Some("back".into());
            }
            Screen::Stats => {
                let s = self.run_stats();
                page.title = "Stats".into();
                page.header = vec![format!("Runs {}   Wins {}", s.runs, s.wins), format!("Stages cleared {}   Best run {}", s.stages, s.best_stage), format!("Earned {}", money(s.earned))];
                page.entries = vec![Entry::new("back", "Back").icon("stats")];
                page.back_key = Some("back".into());
            }
            Screen::Cleared => {
                let run = self.systems.run.as_ref()?;
                page.title = format!("Stage {} cleared", run.k + 1);
                page.header = vec![format!("Time {}   Target {}", time_text(run.time_s()), time_text(run.target_s)), format!("Stage {}  Fast {}  Stunts {}", money(run.pay.stage), money(run.pay.fast), money(run.pay.stunts)), format!("Purse {}", money(self.profile.money))];
                page.entries = vec![Entry::new("continue", "Continue").icon("resume_run")];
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
                            let pct = (run.params.repair_frac(run.k) * 100.0).round() as i64;
                            Entry::new(k, "Repair").icon("reset_road").desc(&format!("Restore {pct}% of the car's health"))
                        } else {
                            let (label, blurb) = fitting::part_label(&self.catalogue, k);
                            let mut e = Entry::new(k, &label).icon(&fitting::part_icon(&self.catalogue, k)).desc(&blurb);
                            if run.held(k) > 0 {
                                e.extra = format!("Level {} -> {}", run.held(k), run.held(k) + 1);
                            }
                            e
                        }
                    })
                    .collect();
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
                page.header = vec![why.to_string(), format!("Stages cleared {} of {}", run.k + won as usize, run.params.stages), format!("Earned {}", money(run.earned)), format!("Purse {}", money(self.profile.money))];
                page.entries = vec![Entry::new("menu", "Main menu").icon("car")];
            }
        }
        Some(page)
    }

    /// A card on a run screen was pressed.
    pub fn run_key(&mut self, key: &str) {
        match (self.systems.run_screen, key) {
            (Screen::Main, "start") => self.run_goto(Screen::Cars),
            (Screen::Main, "shop") => self.run_goto(Screen::Shop),
            (Screen::Main, "stats") => self.run_goto(Screen::Stats),
            (Screen::Cars | Screen::Shop | Screen::Stats, "back") => self.run_goto(Screen::Main),
            (Screen::Cars, k) => {
                if let Some(id) = k.strip_prefix("car:") {
                    let id = id.to_string();
                    self.run_start(&id);
                }
            }
            (Screen::Shop, k) => {
                if let Some(id) = k.strip_prefix("buy:") {
                    let price = self.car_price(id);
                    if self.profile.money >= price && !self.owned_ids().iter().any(|o| o == id) {
                        self.profile.money -= price;
                        self.profile.cars.push(json!(id));
                    }
                    self.run_bump();
                }
            }
            (Screen::Cleared, "continue") => self.run_continue(),
            (Screen::Draft, k) => self.run_pick(k),
            (Screen::Over | Screen::Victory, "menu") => {
                self.run_restore_car();
                self.run_go_main();
            }
            _ => {}
        }
    }

    fn run_goto(&mut self, s: Screen) {
        self.systems.run_screen = s;
        self.run_bump();
    }

    /// After the pay screen: the victory screen, or the draft.
    fn run_continue(&mut self) {
        let Some(mut run) = self.systems.run.take() else { return };
        let pool = self.run_pool(&run);
        run.advance(&pool);
        match run.phase {
            Phase::Victory => {
                self.profile.money += run.victory_bonus;
                self.run_finish_stats(&run, true);
                self.systems.run_screen = Screen::Victory;
            }
            _ => self.systems.run_screen = Screen::Draft,
        }
        self.systems.run = Some(run);
        self.run_bump();
    }

    fn run_pick(&mut self, key: &str) {
        let Some(mut run) = self.systems.run.take() else { return };
        let frac = run.params.repair_frac(run.k);
        let Some(held) = run.pick(key) else {
            self.systems.run = Some(run);
            return;
        };
        if key == REPAIR {
            let d = &mut self.car.damage;
            d.heal(d.max_hp * frac);
        } else {
            self.run_give_part(key, held);
        }
        self.systems.run = Some(run);
        self.run_next_stage();
    }

    /// Fits card `id` at level `held` (1 is the first copy): a second copy is the same part one level stronger.
    fn run_give_part(&mut self, id: &str, held: i64) {
        let level = (held - 1) as f64;
        let at = self.profile.owned["parts"].as_array().and_then(|a| a.iter().position(|p| p["id"] == id));
        match at {
            Some(i) => {
                self.profile.owned["parts"][i]["level"] = json!(level);
                fitting::apply(self);
            }
            None => {
                fitting::got_part(self, id);
                if let Some(p) = self.profile.owned["parts"].as_array_mut().and_then(|a| a.iter_mut().find(|p| p["id"] == id)) {
                    p["level"] = json!(level);
                }
                fitting::apply(self);
            }
        }
    }

    fn run_next_stage(&mut self) {
        if self.run_build_stage() {
            self.systems.run_screen = Screen::Stage;
        } else if let Some(r) = self.systems.run.as_mut() {
            r.quit();
            self.systems.run_screen = Screen::Over;
        }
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

    /// The countdown's remaining whole seconds while it runs.
    pub fn run_countdown(&self) -> Option<i64> {
        let r = self.systems.run.as_ref()?;
        (r.phase == Phase::Countdown).then(|| r.countdown_s.ceil() as i64)
    }
}

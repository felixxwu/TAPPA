//! The solo run kept in the profile after every stage and upgrade, so closing the game never loses it: what is written, the Continue / New run pick, and picking it up again.

use super::{Entry, RunPage, Screen};
use crate::fitting;
use crate::world_systems::run::rng::Rng;
use crate::world_systems::run::{Params, Phase, Reason, Run};
use crate::Game;
use physics::damage::Damage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SAVED_KEY: &str = "run_saved";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedRun {
    pub car: String,
    pub opponent: String,
    pub seed: u64,
    pub rng_state: u64,
    pub rally: usize,
    pub k: usize,
    pub earned: i64,
    pub retries_left: i64,
    pub spent: Vec<usize>,
    pub owned: Value,
    pub hp: f64,
    pub cooling_broken: bool,
    #[serde(default)]
    pub wheel_toe: [f64; 4],
    #[serde(default)]
    pub dents: Vec<f32>,
    #[serde(default)]
    pub damper_wear: [f64; 4],
    #[serde(default)]
    pub tickets: Option<i64>,
    #[serde(default)]
    pub bought: Vec<(String, i64)>,
    #[serde(default)]
    pub bought_before: Vec<(String, i64)>,
    #[serde(default)]
    pub repair: bool,
    #[serde(default)]
    pub wrecked: bool,
}

impl SavedRun {
    pub fn of(run: &Run, owned: &Value, damage: &Damage) -> SavedRun {
        let mut spent: Vec<usize> = run.spent.iter().copied().collect();
        spent.sort_unstable();
        SavedRun {
            car: run.car.clone(),
            opponent: run.opponent.clone(),
            seed: run.seed,
            rng_state: run.rng.state(),
            rally: run.params.rally,
            k: run.k,
            earned: run.earned,
            retries_left: run.retries_left,
            spent,
            owned: owned.clone(),
            hp: damage.hp,
            cooling_broken: damage.cooling_broken,
            wheel_toe: damage.wheel_toe,
            dents: damage.dents.to_flat(),
            damper_wear: damage.damper_wear,
            tickets: Some(run.tickets),
            bought: run.bought.clone(),
            bought_before: run.bought_before.clone(),
            repair: run.repair,
            wrecked: run.wrecked(),
        }
    }

    pub fn into_run(self, mut params: Params) -> Run {
        params.rally = self.rally;
        let mut run = Run::new(&self.car, &self.opponent, 1.0, self.seed, params);
        run.rng = Rng::from_state(self.rng_state);
        run.k = self.k;
        run.earned = self.earned;
        run.retries_left = self.retries_left.min(run.params.retries);
        run.spent = self.spent.into_iter().collect();
        run.tickets = self.tickets.unwrap_or(0);
        (run.bought, run.bought_before, run.repair) = (self.bought, self.bought_before, self.repair);
        run.stopped_by = self.wrecked.then_some(Reason::Wrecked);
        run.phase = Phase::Cleared;
        run
    }
}

impl Game {
    pub fn saved_run(&self) -> Option<SavedRun> {
        self.any_saved_run().filter(|saved| saved.tickets.is_some())
    }

    fn any_saved_run(&self) -> Option<SavedRun> {
        let saved: SavedRun = serde_json::from_value(self.profile.get_setting(SAVED_KEY)?.clone()).ok()?;
        let known = [&saved.car, &saved.opponent].into_iter().all(|id| config::Catalogue::by_id(&self.catalogue.cars, id).is_some());
        known.then_some(saved)
    }

    pub(crate) fn clear_saved_run(&mut self) {
        if self.profile.get_setting(SAVED_KEY).is_some() {
            self.profile.erase_setting(SAVED_KEY, 0.0);
        }
    }

    pub(crate) fn discard_saved_run(&mut self) {
        if let Some(saved) = self.any_saved_run() {
            let mut run = saved.into_run(Params::from_config(&self.config));
            run.quit(0);
            self.run_finish_stats(&mut run, false);
        }
        self.clear_saved_run();
    }

    pub(super) fn save_run(&mut self, run: &Run) {
        if self.systems.lobby().is_some() || !matches!(run.phase, Phase::Cleared | Phase::Upgrades) {
            return;
        }
        if let Ok(value) = serde_json::to_value(SavedRun::of(run, &self.profile.owned, &self.car.damage)) {
            self.profile.set_setting(SAVED_KEY, value, 0.0);
        }
    }

    pub(super) fn forget_ended_run(&mut self, run: &Run) {
        if self.any_saved_run().is_some_and(|saved| saved.seed == run.seed) {
            self.clear_saved_run();
        }
    }

    pub(crate) fn run_save_quit(&mut self) {
        if self.systems.lobby().is_some() || self.systems.run().is_none_or(|r| r.phase != Phase::Upgrades) {
            return;
        }
        self.with_run(|game, run| game.save_run(run));
        self.run_restore_car();
        self.run_go_main();
    }

    pub(crate) fn run_resume(&mut self) {
        let Some(saved) = self.saved_run() else { return self.run_goto(Screen::Main) };
        fitting::switch_to(self, &saved.car);
        fitting::drive(self, saved.owned.clone());
        self.respawn_mend();
        let physics::car::Car { damage: d, dcfg, .. } = &mut self.car;
        d.load_dents(&saved.dents, dcfg);
        d.cooling_broken = saved.cooling_broken;
        d.wheel_toe = saved.wheel_toe;
        d.damper_wear = saved.damper_wear;
        d.carry_hp(saved.hp);
        let mut run = saved.into_run(Params::from_config(&self.config));
        run.pay_mult = self.opponent_pay_mult(&run.opponent);
        run.offers = self.ticket_offers(&run.car);
        self.systems.start_run(run);
        self.run_after_stage();
    }

    pub(super) fn resume_page(&self, page: &mut RunPage) {
        let Some(saved) = self.saved_run() else { return };
        let stages = Params::from_config(&self.config).stages;
        let cleared = saved.k + 1;
        let unit = if cleared == 1 { "stage" } else { "stages" };
        page.title = "Race".into();
        page.header = vec![format!("A run is in progress: Rally {} vs {}", saved.rally + 1, self.car_name(&saved.opponent))];
        page.entries = vec![
            Entry::new("continue", "Continue run").icon("resume_run").desc(&format!("{cleared} {unit} cleared of {stages}, in the {}", self.car_name(&saved.car))),
            Entry::new("new", "New run").icon("race").desc("Pick an opponent. The saved run is discarded"),
        ];
        page.back_key = Some("back".into());
    }
}

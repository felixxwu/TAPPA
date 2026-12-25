//! The sound lab's way into the game's mixer: plays catalogue rows, the driving sounds and an engine underneath, for `tools/sound_lab.html`.

use crate::buses::{Buses, DEFAULT_ENGINE_VOLUME};
use crate::car_noises::{CarNoises, CarNow};
use crate::driving::{layers, DrivingIn, WheelIn};
use crate::fall_curve::landing_s;
use crate::falls::{Falling, Falls};
use crate::impacts::{ImpactIn, Impacts, Material};
use crate::noise::Noise;
use crate::scrape::{ScrapeIn, Scraping, SCRAPE};
use crate::stones::Stones;
use crate::synth_config::synth_config;
use crate::sounds;
use config::{Catalogue, Config, Value};
use serde_json::Value as Json;
use std::collections::HashMap;
use synth::db_to_linear;
use synth::layer::LayerFrame;
use synth::mix::{ring, silent_frames, silent_layers, slot, Bus, Command, EngineFrame, Mixer, Sender, SlotWriter, ENGINES, LAYERS, LAYERS_PER_CAR};
use synth::shot::Shot;
use synth::{Inputs, Synth};
use wasm_bindgen::prelude::*;

const SETTLE_S: f64 = 0.5;
const MEASURE_S: f64 = 1.0;
const LONGEST_SHOT_S: f64 = 6.0;
const INAUDIBLE: f32 = 0.001;
const HELD: usize = LAYERS_PER_CAR;

fn car_config(car: usize) -> Config {
    let catalogue = Catalogue::authored();
    let authored = Config::defaults();
    let mut cfg = authored.clone();
    catalogue.apply_car(&mut cfg, &authored, car.min(catalogue.cars.len() - 1));
    cfg
}

fn parse(row: &str) -> Json {
    serde_json::from_str(row).unwrap_or_default()
}

fn number(row: &Json, path: &str) -> f32 {
    row.pointer(&format!("/{path}")).and_then(Json::as_f64).unwrap_or(0.0) as f32
}

fn wheels(surface: &str, speed_ms: f64, slip_ms: f64, slip_use: f64, load: f64) -> [WheelIn; 4] {
    let (road, tarmac, ice) = match surface {
        "tarmac" => (1.0, 1.0, 0.0),
        "grass" => (0.0, 0.0, 0.0),
        "ice" => (1.0, 0.0, 1.0),
        _ => (1.0, 0.0, 0.0),
    };
    let moving = speed_ms >= 1.0;
    let (tread_ms, side_ms) = if moving { (speed_ms, slip_ms) } else { (speed_ms + slip_ms, 0.0) };
    std::array::from_fn(|i| WheelIn { live: true, right: i % 2 == 1, ground_ms: speed_ms, tread_ms, side_ms, slip_use, load, road, tarmac, ice })
}

fn material(name: &str) -> Material {
    match name {
        "stone" => Material::Stone,
        "wood" => Material::Wood,
        "metal" => Material::Metal,
        "tree" => Material::Tree,
        "fence" => Material::Fence,
        _ => Material::Ground,
    }
}

fn car_noises(id: &str, strength: f64, side: f32, cfg: &Config) -> Vec<Noise> {
    let still = CarNow { wheels_down: 4, into_stop: [-1.0; 4], right: [false, true, false, true], ..Default::default() };
    let mut car = CarNoises::default();
    car.settle(&still);
    car.step(&still, 0.0, cfg);
    let moment = match id {
        "land" => {
            car.step(&CarNow { wheels_down: 0, ..still }, cfg.f64("sfx_land_air_s"), cfg);
            CarNow { fall_ms: strength, ..still }
        }
        "bottom_out" => CarNow { into_stop: still.right.map(|right| if side == 0.0 || right == (side > 0.0) { strength } else { -1.0 }), ..still },
        "gear_shift" => CarNow { gear: 1, ..still },
        "handbrake" => CarNow { handbrake: true, ..still },
        "wreck" => return vec![Noise { id: "wreck", gain_db: 0.0, pan: 0.0, at: None }],
        "knock_person" => return vec![Noise { id: "knock_person", gain_db: 0.0, pan: 0.0, at: None }],
        _ => return Vec::new(),
    };
    car.step(&moment, 0.0, cfg)
}

fn levels(out: &[f32], rate: f64) -> Vec<f32> {
    let heard = out.chunks(2).rposition(|f| f.iter().any(|x| x.abs() > INAUDIBLE)).map_or(0, |i| i + 1);
    let used = &out[..heard * 2];
    let peak = used.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let power = used.iter().map(|x| x * x).sum::<f32>() / used.len().max(1) as f32;
    vec![peak, power.sqrt(), (heard as f64 / rate) as f32]
}

#[wasm_bindgen]
pub fn sound_rows() -> String {
    Json::Array(Catalogue::authored().sounds.iter().map(Value::to_json).collect()).to_string()
}

#[wasm_bindgen]
pub fn sound_gain_db() -> f64 {
    Config::defaults().get("sfx_gearbox_volume_db").and_then(Value::as_f64).unwrap_or(0.0)
}

#[wasm_bindgen]
pub fn sound_cars() -> String {
    let cars: Vec<Json> = Catalogue::authored()
        .cars
        .iter()
        .enumerate()
        .map(|(i, car)| serde_json::json!({"name": car.get("name").and_then(Value::as_str), "redline": car_config(i).f64("redline_rpm")}))
        .collect();
    Json::Array(cars).to_string()
}

#[wasm_bindgen]
pub struct SoundLab {
    rate: f64,
    commands: Sender<Command>,
    slot: SlotWriter,
    mixer: Mixer,
    engines: [EngineFrame; ENGINES],
    layers: [LayerFrame; LAYERS],
    car: Option<usize>,
    cfg: Config,
    as_in_game: bool,
    driving: Option<DrivingIn>,
    shots: HashMap<String, Shot>,
    stones: Stones,
    impacts: Impacts,
    hits: Vec<ImpactIn>,
    falls: Falls,
    scraping: Scraping,
    touch: Option<ScrapeIn>,
}

#[wasm_bindgen]
impl SoundLab {
    #[wasm_bindgen(constructor)]
    pub fn new(rate: f64) -> SoundLab {
        let (mut commands, receiver) = ring();
        let (writer, reader) = slot();
        let mut volumes = Buses::default();
        volumes.create(Bus::Engine);
        if let Some(db) = volumes.set_slider(Bus::Engine, DEFAULT_ENGINE_VOLUME, 0.0) {
            let _ = commands.push(Command::BusDb { bus: Bus::Engine, db: db as f32 });
        }
        SoundLab {
            rate,
            commands,
            slot: writer,
            mixer: Mixer::new(rate, receiver, reader),
            engines: silent_frames(),
            layers: silent_layers(),
            car: None,
            cfg: Config::defaults(),
            as_in_game: false,
            driving: None,
            shots: HashMap::new(),
            stones: Stones::new(1),
            impacts: Impacts::default(),
            hits: Vec::new(),
            falls: Falls::default(),
            scraping: Scraping::default(),
            touch: None,
        }
    }

    pub fn play(&mut self, row: &str, gain_db: f32) {
        let row = parse(row);
        let mut shot = Shot::read(|f| number(&row, f));
        shot.gain *= 10f32.powf(gain_db / 20.0);
        let _ = self.commands.push(Command::Shot(shot));
    }

    pub fn hold(&mut self, row: &str) {
        let row = parse(row);
        self.layers[HELD] = LayerFrame::read(|f| number(&row, f));
        self.publish();
    }

    pub fn release(&mut self) {
        self.layers[HELD] = LayerFrame::default();
        self.publish();
    }

    pub fn engine(&mut self, car: usize, rpm: f64, throttle: f64) {
        if self.car != Some(car) {
            let synth = Box::new(Synth::new(&synth_config(&car_config(car)), self.rate));
            self.car = self.commands.push(Command::Engine { voice: 0, synth }).is_ok().then_some(car);
        }
        self.engines[0] = EngineFrame { inputs: Inputs { rpm, throttle, ..Default::default() }, volume_db: 0.0, silent: false };
        self.publish();
    }

    pub fn engine_off(&mut self) {
        self.engines = silent_frames();
        self.publish();
    }

    pub fn drive(&mut self, rows: &str, surface: &str, speed_ms: f64, slip_ms: f64, slip_use: f64, load: f64) {
        self.take_rows(rows);
        let input = DrivingIn { speed_ms, snowy: matches!(surface, "snow" | "ice"), volume_db: 0.0, wheels: wheels(surface, speed_ms, slip_ms, slip_use, load) };
        self.layers[..LAYERS_PER_CAR].copy_from_slice(&layers(&input, &self.cfg));
        self.driving = Some(input);
        self.publish();
    }

    pub fn park(&mut self) {
        self.driving = None;
        self.layers[..LAYERS_PER_CAR].fill(LayerFrame::default());
        self.publish();
    }

    pub fn hit(&mut self, rows: &str, dv_ms: f64, side: f32, struck: &str) {
        self.take_rows(rows);
        self.hits.push(ImpactIn { dv_ms, side, material: material(struck) });
    }

    pub fn scrape(&mut self, rows: &str, speed_ms: f64, side: f32, touched: &str) {
        self.take_rows(rows);
        self.touch = Some(ScrapeIn { speed_ms, side, material: material(touched) });
    }

    pub fn scrape_end(&mut self) {
        self.touch = None;
    }

    pub fn fell(&mut self, rows: &str, size: f64, speed_ms: f64) {
        self.take_rows(rows);
        let tree = Falling { size, speed_ms, at: [0.0; 3], lands_in_s: landing_s(self.cfg.f64("tree_fell_duration_s")) };
        let crack = self.falls.start(tree, &self.cfg);
        self.sound(crack);
    }

    pub fn car_noise(&mut self, rows: &str, id: &str, strength: f64, side: f32) {
        self.take_rows(rows);
        for noise in car_noises(id, strength, side, &self.cfg) {
            self.sound(noise);
        }
    }

    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let dt_s = frames as f64 / self.rate;
        let stone = self.driving.as_ref().and_then(|input| self.stones.step(input, dt_s, &self.cfg));
        let mut noises: Vec<Noise> = stone.map(|(gain_db, pan)| Noise { id: "stone", gain_db, pan, at: None }).into_iter().collect();
        noises.extend(self.falls.step(dt_s, &self.cfg));
        noises.extend(self.impacts.step(&std::mem::take(&mut self.hits), dt_s, &self.cfg));
        for noise in noises {
            self.sound(noise);
        }
        self.scraping.step(self.touch, dt_s, &self.cfg);
        self.publish();
        let mut out = vec![[0.0; 2]; frames];
        self.mixer.render(&mut out);
        out.into_flattened()
    }

    fn take_rows(&mut self, rows: &str) {
        let rows = parse(rows);
        let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
        let named = || rows.iter().filter_map(|row| Some((row.get("id")?.as_str()?.to_string(), row)));
        sounds::set(named().map(|(id, row)| (id, LayerFrame::read(|f| number(row, f)))));
        self.shots = named().filter(|(_, row)| row.get("parts").is_some()).map(|(id, row)| (id, Shot::read(|f| number(row, f)))).collect();
        if !std::mem::replace(&mut self.as_in_game, true) {
            let top = self.cfg.f64("master_slider_top_db") as f32;
            let _ = self.commands.push(Command::BusDb { bus: Bus::Master, db: top });
        }
    }

    fn sound(&mut self, noise: Noise) {
        let Some(mut shot) = self.shots.get(noise.id).copied() else { return };
        shot.gain *= db_to_linear(noise.gain_db) as f32;
        shot.pan = noise.pan;
        let _ = self.commands.push(Command::Shot(shot));
    }

    fn publish(&mut self) {
        self.layers[SCRAPE] = self.scraping.layer(0.0, &self.cfg);
        self.slot.write(&self.engines, &self.layers);
    }

    pub fn measure(&self, row: &str, gain_db: f32) -> Vec<f32> {
        let mut lab = SoundLab::new(self.rate);
        let frames = |s: f64| (s * self.rate) as usize;
        if parse(row).get("amp").is_some() {
            lab.hold(row);
            lab.render(frames(SETTLE_S));
            return levels(&lab.render(frames(MEASURE_S)), self.rate);
        }
        lab.play(row, gain_db);
        levels(&lab.render(frames(LONGEST_SHOT_S)), self.rate)
    }

    pub fn measure_engine(&self, car: usize, rpm: f64) -> Vec<f32> {
        let mut lab = SoundLab::new(self.rate);
        lab.engine(car, rpm, 1.0);
        lab.render((SETTLE_S * self.rate) as usize);
        levels(&lab.render((MEASURE_S * self.rate) as usize), self.rate)
    }
}

//! The sound lab's way into the game's mixer: plays catalogue rows, the driving sounds and an engine underneath, for `tools/sound_lab.html`.

use crate::driving::{layers, DrivingIn, WheelIn};
use crate::stones::Stones;
use crate::synth_config::synth_config;
use crate::sounds;
use config::{Catalogue, Config, Value};
use serde_json::Value as Json;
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

struct Driving {
    input: DrivingIn,
    stone: Option<Shot>,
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
    driving: Option<Driving>,
    stones: Stones,
}

#[wasm_bindgen]
impl SoundLab {
    #[wasm_bindgen(constructor)]
    pub fn new(rate: f64) -> SoundLab {
        let (commands, receiver) = ring();
        let (writer, reader) = slot();
        SoundLab { rate, commands, slot: writer, mixer: Mixer::new(rate, receiver, reader), engines: silent_frames(), layers: silent_layers(), car: None, cfg: Config::defaults(), driving: None, stones: Stones::new(1) }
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
        let rows = parse(rows);
        let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
        sounds::set(rows.iter().filter_map(|row| Some((row.get("id")?.as_str()?.to_string(), LayerFrame::read(|f| number(row, f))))));
        let stone = rows.iter().find(|row| row.get("id").and_then(Json::as_str) == Some("stone")).map(|row| Shot::read(|f| number(row, f)));
        let input = DrivingIn { speed_ms, snowy: matches!(surface, "snow" | "ice"), volume_db: 0.0, wheels: wheels(surface, speed_ms, slip_ms, slip_use, load) };
        self.layers[..LAYERS_PER_CAR].copy_from_slice(&layers(&input, &self.cfg));
        if self.driving.is_none() {
            let top = self.cfg.f64("master_slider_top_db") as f32;
            let _ = self.commands.push(Command::BusDb { bus: Bus::Master, db: top });
        }
        self.driving = Some(Driving { input, stone });
        self.publish();
    }

    pub fn park(&mut self) {
        self.driving = None;
        self.layers[..LAYERS_PER_CAR].fill(LayerFrame::default());
        self.publish();
    }

    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        if let Some(Driving { input, stone: Some(stone) }) = &self.driving {
            if let Some((gain_db, pan)) = self.stones.step(input, frames as f64 / self.rate, &self.cfg) {
                let mut shot = *stone;
                shot.gain *= db_to_linear(gain_db) as f32;
                shot.pan = pan;
                let _ = self.commands.push(Command::Shot(shot));
            }
        }
        let mut out = vec![[0.0; 2]; frames];
        self.mixer.render(&mut out);
        out.into_flattened()
    }

    fn publish(&mut self) {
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

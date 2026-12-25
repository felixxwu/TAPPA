//! The sound lab's way into the game's mixer: plays catalogue rows, a held layer and an engine underneath, for `tools/sound_lab.html`.

use crate::synth_config::synth_config;
use config::{Catalogue, Config, Value};
use serde_json::Value as Json;
use synth::layer::LayerFrame;
use synth::mix::{ring, silent_frames, silent_layers, slot, Command, EngineFrame, Mixer, Sender, SlotWriter, ENGINES, LAYERS};
use synth::shot::Shot;
use synth::{Inputs, Synth};
use wasm_bindgen::prelude::*;

const SETTLE_S: f64 = 0.5;
const MEASURE_S: f64 = 1.0;
const LONGEST_SHOT_S: f64 = 6.0;
const INAUDIBLE: f32 = 0.001;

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
}

#[wasm_bindgen]
impl SoundLab {
    #[wasm_bindgen(constructor)]
    pub fn new(rate: f64) -> SoundLab {
        let (commands, receiver) = ring();
        let (writer, reader) = slot();
        SoundLab { rate, commands, slot: writer, mixer: Mixer::new(rate, receiver, reader), engines: silent_frames(), layers: silent_layers(), car: None }
    }

    pub fn play(&mut self, row: &str, gain_db: f32) {
        let row = parse(row);
        let mut shot = Shot::read(|f| number(&row, f));
        shot.gain *= 10f32.powf(gain_db / 20.0);
        let _ = self.commands.push(Command::Shot(shot));
    }

    pub fn hold(&mut self, row: &str) {
        let row = parse(row);
        self.layers[0] = LayerFrame::read(|f| number(&row, f));
        self.publish();
    }

    pub fn release(&mut self) {
        self.layers[0] = LayerFrame::default();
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

    pub fn render(&mut self, frames: usize) -> Vec<f32> {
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

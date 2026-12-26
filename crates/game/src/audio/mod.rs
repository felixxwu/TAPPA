//! The game's side of audio: pure state and commands. The audio thread that plays them lives in `platform`, so tests need no device.

pub mod alerts;
pub mod buses;
mod car_feed;
pub mod car_noises;
pub mod driving;
mod driving_feed;
pub mod engine_feed;
pub mod falls;
pub mod forest;
pub mod impacts;
pub mod library;
pub mod lobby_hits;
pub mod music_director;
pub mod noise;
pub mod rattle;
pub mod rolling;
pub mod schedule;
pub mod scrape;
pub mod skids;
pub mod sounds;
pub mod steam;
pub mod stones;
mod synth_config;
pub mod weather;

pub(crate) use car_feed::largest;

use crate::Game;

pub const MASTER_VOLUME_KEY: &str = "master_volume";
pub const MUSIC_VOLUME_KEY: &str = "music_volume";
pub const EFFECTS_VOLUME_KEY: &str = "effects_volume";
pub const DEFAULT_EFFECTS_VOLUME: f64 = 1.0;
const LONGEST_EASE_S: f64 = 0.1;
pub const ENGINE_VOLUME_KEY: &str = "engine_volume";
pub use buses::DEFAULT_ENGINE_VOLUME;
use buses::Buses;
use config::Config;
use gdcompat::streams::make_stream;
use gdcompat::Vec3;
use noise::Noise;
use serde_json::Value;
use synth::layer::LayerFrame;
use synth::mix::{Bus, Command, EngineFrame, LAYERS_PER_CAR};

pub use music_director::{Context, MusicAction, MusicDirector};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeepSpec {
    pub hz: f64,
    pub sec: f64,
    pub db: f64,
    pub decay: f64,
}

pub struct Audio {
    pub music: MusicDirector,
    pub buses: Buses,
    pub seat: bool,
    headless: bool,
    sfx_enabled: bool,
    beep_defaults: BeepSpec,
    master_slider_top_db: f64,
    engine_off: bool,
    shared_db: f64,
    commands: Vec<Command>,
    engine_frame: Option<EngineFrame>,
    engine_cues: Vec<synth::mix::Cue>,
    layers: Option<[LayerFrame; LAYERS_PER_CAR]>,
    stones: stones::Stones,
    drawn_tick: i64,
    weather: weather::Weather,
    forest: forest::Forest,
    rattle: rattle::Rattle,
    noises: Vec<Noise>,
    impacts: impacts::Impacts,
    pub(crate) falls: falls::Falls,
    scraping: scrape::Scraping,
    car_noises: car_noises::CarNoises,
    alerts: alerts::Alerts,
}

impl Audio {
    pub fn new(cfg: &Config, seed: i64, headless: bool, stall_recovery: bool) -> Audio {
        let mut music = MusicDirector::new(library::Library::authored(), make_stream(seed, "music", 0), cfg.f64("music_stall_threshold_sec"), cfg.f64("music_resume_stable_sec"));
        music.stall_recovery = stall_recovery;
        music.audible = !headless;
        let mut a = Audio {
            music,
            buses: Buses::default(),
            seat: false,
            headless,
            sfx_enabled: cfg.bool("sfx_enabled"),
            beep_defaults: BeepSpec { hz: cfg.f64("sfx_beep_frequency_hz"), sec: cfg.f64("sfx_beep_duration_sec"), db: cfg.f64("sfx_beep_volume_db"), decay: cfg.f64("sfx_beep_decay") },
            master_slider_top_db: cfg.f64("master_slider_top_db"),
            engine_off: false,
            shared_db: cfg.f64("sfx_gearbox_volume_db"),
            commands: Vec::new(),
            engine_frame: None,
            engine_cues: Vec::new(),
            layers: None,
            stones: stones::Stones::new(seed),
            drawn_tick: 0,
            weather: Default::default(),
            forest: Default::default(),
            rattle: Default::default(),
            noises: Vec::new(),
            impacts: Default::default(),
            falls: Default::default(),
            scraping: Default::default(),
            car_noises: Default::default(),
            alerts: Default::default(),
        };
        a.buses.create(Bus::Sfx);
        if !headless {
            a.buses.create(Bus::Music);
            a.buses.create(Bus::Engine);
            a.set_music_volume(music_director::DEFAULT_VOLUME);
            a.set_engine_volume(DEFAULT_ENGINE_VOLUME);
        }
        a.set_master_volume(music_director::DEFAULT_MASTER_VOLUME);
        a
    }

    pub fn beep_spec(&self, hz: f64, sec: f64, db: f64) -> Option<BeepSpec> {
        if !self.sfx_enabled {
            return None;
        }
        let d = self.beep_defaults;
        let spec = BeepSpec { hz: if hz > 0.0 { hz } else { d.hz }, sec: if sec > 0.0 { sec } else { d.sec }, db: d.db + db, decay: d.decay };
        (spec.hz > 0.0 && spec.sec > 0.0).then_some(spec)
    }

    pub fn play_beep(&mut self, hz: f64, sec: f64, db: f64) -> bool {
        if self.headless {
            return false;
        }
        let Some(s) = self.beep_spec(hz, sec, db) else { return false };
        self.commands.push(Command::Beep { hz: s.hz as f32, sec: s.sec as f32, amp: db_to_linear(s.db) as f32, decay: s.decay as f32 });
        true
    }

    pub fn play(&mut self, id: &str, gain_db: f64, pan: f32) -> bool {
        self.queue(id, gain_db, pan, false)
    }

    pub fn play_outside(&mut self, id: &str, gain_db: f64, pan: f32) -> bool {
        self.queue(id, gain_db, pan, true)
    }

    fn queue(&mut self, id: &str, gain_db: f64, pan: f32, outside: bool) -> bool {
        if self.headless || !self.sfx_enabled {
            return false;
        }
        let Some(mut shot) = sounds::shot(id) else { return false };
        shot.gain *= db_to_linear(gain_db) as f32;
        (shot.pan, shot.outside) = (pan, outside);
        self.commands.push(Command::Shot(shot));
        true
    }

    pub fn note(&mut self, noise: Noise) {
        if !self.headless && self.sfx_enabled && noise.gain_db.is_finite() {
            self.noises.push(noise);
        }
    }

    pub fn waiting(&self) -> usize {
        self.noises.len()
    }

    pub fn play_message(&mut self, id: &str) -> bool {
        self.play(id, self.shared_db, 0.0)
    }

    pub fn play_shared(&mut self, id: &str) -> bool {
        !self.seat && self.play_message(id)
    }

    pub fn set_effects_volume(&mut self, linear: f64) -> f64 {
        self.set_bus(Bus::Sfx, linear, 0.0)
    }

    pub fn set_engine_volume(&mut self, linear: f64) -> f64 {
        let lin = self.set_bus(Bus::Engine, linear, 0.0);
        self.engine_off = lin <= 0.0;
        lin
    }

    pub fn set_music_volume(&mut self, linear: f64) -> f64 {
        self.set_bus(Bus::Music, linear, 0.0)
    }

    pub fn set_master_volume(&mut self, linear: f64) -> f64 {
        let lin = self.set_bus(Bus::Master, linear, self.master_slider_top_db);
        self.commands.push(Command::BusMute { bus: Bus::Master, mute: lin <= 0.0 });
        lin
    }

    fn set_bus(&mut self, bus: Bus, linear: f64, top_db: f64) -> f64 {
        let lin = linear.clamp(0.0, 1.0);
        if let Some(db) = self.buses.set_slider(bus, lin, top_db) {
            self.commands.push(Command::BusDb { bus, db: db as f32 });
        }
        lin
    }

    pub fn update(&mut self, now: f64, ctx: Context) {
        self.music.tick(now, ctx);
        if self.buses.exists(Bus::Engine) {
            self.commands.push(Command::BusMute { bus: Bus::Engine, mute: ctx.loading || self.engine_off });
        }
        for a in std::mem::take(&mut self.music.actions) {
            match a {
                MusicAction::StopAll => self.commands.push(Command::StopMusic),
                MusicAction::Launch(f) => {
                    if let (Some(id), Some(song)) = (self.music.library.track_id(&f.song, f.segment), self.music.library.song(&f.song)) {
                        let (lead_in_sec, body_sec) = (schedule::lead_in_sec(song.bpm) as f32, schedule::loop_body_sec(song.bpm) as f32);
                        self.commands.push(Command::PlayTrack { id, from_sec: f.from_offset as f32, lead_in_sec, body_sec });
                    }
                }
            }
        }
    }

    pub fn publish_engine(&mut self, frame: EngineFrame, cues: Vec<synth::mix::Cue>) {
        self.engine_frame = Some(frame);
        self.engine_cues.extend(cues);
    }

    pub fn take_engine_frame(&mut self) -> Option<EngineFrame> {
        self.engine_frame.take()
    }

    pub fn take_engine_cues(&mut self) -> Vec<synth::mix::Cue> {
        std::mem::take(&mut self.engine_cues)
    }

    pub fn publish_layers(&mut self, layers: [LayerFrame; LAYERS_PER_CAR]) {
        self.layers = (!self.headless).then_some(layers);
    }

    pub fn take_layers(&mut self) -> Option<[LayerFrame; LAYERS_PER_CAR]> {
        self.layers.take()
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    pub fn row(&self, tick: i64) -> Value {
        crate::trace::audio_row(tick, self.music.trace_state(), &self.buses.row())
    }
}

fn db_to_linear(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

impl Game {
    pub fn engine_config_for_model(&self, car: &str) -> Option<Config> {
        let model = crate::fitting::car_in_model_key(car);
        let index = self.catalogue.cars.iter().position(|c| c.get("id").and_then(config::Value::as_str) == Some(model))?;
        let mut cfg = self.authored.clone();
        self.catalogue.apply_car(&mut cfg, &self.authored, index);
        Some(cfg)
    }

    pub fn update_engine_audio(&mut self, camera: Option<[f32; 3]>) {
        let o = self.car.vehicle.transform.origin;
        let dist_sq = camera.map(|c| ((c[0] - o.x) as f64).powi(2) + ((c[1] - o.y) as f64).powi(2) + ((c[2] - o.z) as f64).powi(2));
        let wheel_speed = self.car.drivetrain.driveline_omega() * self.fitted.f64("wheel_radius");
        let (frame, cues) = engine_feed::local_frame(&mut self.car.drivetrain.engine, &self.fitted, wheel_speed, dist_sq);
        self.audio.publish_engine(frame, cues);
        let input = self.driving_in(engine_feed::distance_db(dist_sq, &self.fitted));
        let mut layers = driving::layers(&input, &self.fitted);
        layers[scrape::SCRAPE] = self.audio.scraping.layer(input.volume_db, &self.fitted);
        let dt_s = (self.tick_no - self.audio.drawn_tick) as f64 * crate::tick::TICK_DT;
        self.audio.drawn_tick = self.tick_no;
        self.add_surroundings(&mut layers, &input, dt_s.clamp(0.0, LONGEST_EASE_S));
        self.audio.publish_layers(layers);
        self.throw_stones(&input, dt_s);
        self.play_noises(camera, input.volume_db);
    }

    fn play_noises(&mut self, camera: Option<[f32; 3]>, car_db: f64) {
        for noise in std::mem::take(&mut self.audio.noises) {
            let (distance_db, pan) = noise.at.map_or((car_db, noise.pan), |at| self.heard_at(at, camera));
            if !self.menu_up && distance_db > self.fitted.f64("engine_audio_max_attenuation_db") {
                self.audio.play_outside(noise.id, noise.gain_db + distance_db, pan);
            }
        }
    }

    fn heard_at(&self, at: [f32; 3], camera: Option<[f32; 3]>) -> (f64, f32) {
        let car = &self.car.vehicle.transform;
        let ear = camera.map_or(car.origin, |c| Vec3::new(c[0], c[1], c[2]));
        let away = Vec3::new(at[0], at[1], at[2]) - ear;
        let side = if away.length_squared() > 0.0 { away.normalized().dot(car.basis.column(0)) } else { 0.0 };
        (engine_feed::distance_db(Some(away.length_squared() as f64), &self.fitted), side * self.fitted.f64("sfx_side_pan") as f32)
    }

    fn add_surroundings(&mut self, layers: &mut [LayerFrame; LAYERS_PER_CAR], input: &driving::DrivingIn, dt_s: f64) {
        let damage = &self.car.damage;
        let heat = damage.engine_temp / self.car.dcfg.engine_temp_max_c;
        layers[steam::STEAM] = steam::steam(damage.cooling_broken && !self.systems.wrecked(), heat, input.volume_db, &self.fitted);
        if self.audio.seat {
            return;
        }
        let fade = self.weather_fade() as f64;
        layers[weather::WEATHER] = self.audio.weather.step(&self.systems.shown, fade, dt_s, &self.fitted);
        let (trees, at, reach) = (self.trees.as_ref(), self.car.vehicle.transform.origin, self.fitted.f64("sfx_forest_reach_m") as f32);
        let near = || trees.map_or(0, |t| t.standing_near(at.x, at.z, reach).len());
        layers[forest::FOREST] = self.audio.forest.step(near, input.speed_ms, dt_s, &self.fitted);
    }

    fn throw_stones(&mut self, input: &driving::DrivingIn, dt_s: f64) {
        if self.menu_up || input.volume_db <= self.fitted.f64("engine_audio_max_attenuation_db") {
            return;
        }
        if let Some((gain_db, pan)) = self.audio.stones.step(input, dt_s, &self.fitted) {
            self.audio.play_outside("stone", gain_db + input.volume_db, pan);
        }
    }
}

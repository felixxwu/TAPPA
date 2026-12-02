//! The game's side of audio (`audio.gd`, `music_director.gd`, `engine_audio.gd`): pure state and commands. The audio thread that plays them lives in `platform`, so tests need no device.

pub mod buses;
pub mod engine_feed;
pub mod library;
pub mod music_director;
pub mod schedule;

use crate::Game;
use buses::Buses;
use config::Config;
use gdcompat::streams::make_stream;
use serde_json::{json, Value};
use synth::mix::{Bus, Command, EngineFrame};

pub use music_director::{Context, MusicAction, MusicDirector};

/// `Audio.beep_spec`: a beep request with the configured defaults filled in.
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
    pub engine: engine_feed::EngineAudio,
    headless: bool,
    sfx_enabled: bool,
    beep_defaults: BeepSpec,
    beeps: Vec<Value>,
    commands: Vec<Command>,
    engine_frame: Option<EngineFrame>,
}

impl Audio {
    /// `headless` games log beeps and keep the music state moving but queue no commands, like Godot's dummy audio.
    pub fn new(cfg: &Config, seed: i64, headless: bool, stall_recovery: bool) -> Audio {
        let mut music = MusicDirector::new(library::Library::authored(), make_stream(seed, "music", 0), cfg.f64("music_stall_threshold_sec"), cfg.f64("music_resume_stable_sec"));
        music.stall_recovery = stall_recovery;
        music.audible = !headless;
        let mut a = Audio {
            music,
            buses: Buses::default(),
            engine: Default::default(),
            headless,
            sfx_enabled: cfg.bool("sfx_enabled"),
            beep_defaults: BeepSpec { hz: cfg.f64("sfx_beep_frequency_hz"), sec: cfg.f64("sfx_beep_duration_sec"), db: cfg.f64("sfx_beep_volume_db"), decay: cfg.f64("sfx_beep_decay") },
            beeps: Vec::new(),
            commands: Vec::new(),
            engine_frame: None,
        };
        a.buses.create(Bus::Sfx);
        if !headless {
            a.buses.create(Bus::Music);
            a.buses.create(Bus::Engine);
            a.set_music_volume(music_director::DEFAULT_VOLUME);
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

    /// `Audio.play_beep`: always logged for the replay trace (zeros mean "the default"), queued to the audio thread unless headless.
    pub fn play_beep(&mut self, hz: f64, sec: f64, db: f64) -> bool {
        self.beeps.push(json!({"hz": hz, "sec": sec, "db": db}));
        if self.headless {
            return false;
        }
        let Some(s) = self.beep_spec(hz, sec, db) else { return false };
        self.commands.push(Command::Beep { hz: s.hz as f32, sec: s.sec as f32, amp: db_to_linear(s.db) as f32, decay: s.decay as f32 });
        true
    }

    /// Beeps since the last call, for `GameTrace.read`.
    pub fn take_beeps(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.beeps)
    }

    /// Applies a slider value; returns the clamped value for the caller to save.
    pub fn set_music_volume(&mut self, linear: f64) -> f64 {
        self.set_bus(Bus::Music, linear)
    }

    pub fn set_master_volume(&mut self, linear: f64) -> f64 {
        let lin = self.set_bus(Bus::Master, linear);
        self.commands.push(Command::BusMute { bus: Bus::Master, mute: lin <= 0.0 });
        lin
    }

    fn set_bus(&mut self, bus: Bus, linear: f64) -> f64 {
        let lin = linear.clamp(0.0, 1.0);
        if let Some(db) = self.buses.set_slider(bus, lin) {
            self.commands.push(Command::BusDb { bus, db: db as f32 });
        }
        lin
    }

    /// One frame of music: the director's decisions become commands, and the engine bus mutes while a loading screen is up.
    pub fn update(&mut self, now: f64, ctx: Context) {
        self.music.tick(now, ctx);
        if self.buses.exists(Bus::Engine) {
            self.commands.push(Command::BusMute { bus: Bus::Engine, mute: ctx.loading });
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

    /// Hands the engine state to the audio side: the frame replaces the slot's value, the cues each play once.
    pub fn publish_engine(&mut self, frame: EngineFrame, cues: Vec<synth::mix::Cue>) {
        self.engine_frame = Some(frame);
        self.commands.extend(cues.into_iter().map(Command::Cue));
    }

    pub fn take_engine_frame(&mut self) -> Option<EngineFrame> {
        self.engine_frame.take()
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    /// The tick's `audio` row for the replay trace.
    pub fn row(&self, tick: i64) -> Value {
        crate::trace::audio_row(tick, self.music.trace_state(), &self.buses.row())
    }
}

fn db_to_linear(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

impl Game {
    /// Frame side (`engine_audio.gd` `_process`): reads the engine's audio state and queues it. `camera` is where the player listens from.
    pub fn update_engine_audio(&mut self, camera: Option<[f32; 3]>) {
        let o = self.car.vehicle.transform.origin;
        let dist_sq = camera.map(|c| ((c[0] - o.x) as f64).powi(2) + ((c[1] - o.y) as f64).powi(2) + ((c[2] - o.z) as f64).powi(2));
        let wheel_speed = self.car.drivetrain.driveline_omega() * self.fitted.f64("wheel_radius");
        let (frame, cues) = self.audio.engine.frame(&mut self.car.drivetrain.engine, &self.fitted, wheel_speed, dist_sq);
        self.audio.publish_engine(frame, cues);
    }
}

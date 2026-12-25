//! The four mix buses and their volumes; the audio thread holds the real gains, this is the game's record of what it asked for.

pub use synth::mix::Bus;

pub const DEFAULT_ENGINE_VOLUME: f64 = 0.7;
pub const ALL: [Bus; 4] = [Bus::Master, Bus::Music, Bus::Engine, Bus::Sfx];

pub fn name(b: Bus) -> &'static str {
    match b {
        Bus::Master => "Master",
        Bus::Music => "Music",
        Bus::Engine => "Engine",
        Bus::Sfx => "SFX",
    }
}

pub fn linear_to_db(x: f64) -> f64 {
    20.0 * x.log10()
}

pub fn slider_to_amplitude(position: f64) -> f64 {
    position.clamp(0.0, 1.0).powf(1.66)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buses {
    db: [Option<f64>; 4],
}

impl Default for Buses {
    fn default() -> Buses {
        Buses { db: [Some(0.0), None, None, None] }
    }
}

impl Buses {
    pub fn create(&mut self, b: Bus) {
        self.db[b as usize].get_or_insert(0.0);
    }

    pub fn exists(&self, b: Bus) -> bool {
        self.db[b as usize].is_some()
    }

    pub fn db(&self, b: Bus) -> Option<f64> {
        self.db[b as usize]
    }

    pub fn set_slider(&mut self, b: Bus, linear: f64, top_db: f64) -> Option<f64> {
        let slot = &mut self.db[b as usize];
        slot.as_ref()?;
        let db = top_db + linear_to_db(slider_to_amplitude(linear).max(0.0001));
        *slot = Some(db);
        Some(db)
    }

    pub fn row(&self) -> Vec<(&'static str, Option<f64>)> {
        ALL.iter().map(|&b| (name(b), self.db(b))).collect()
    }
}

//! The audio thread's side of the game: a latest-value slot for engines and layers, a command ring, and the mixer that renders both into device samples.

use crate::layer::{LayerFrame, LayerVoice, Peak};
use crate::limiter::Limiter;
use crate::muffle::Muffle;
use crate::noise::Noise;
use crate::shot::{self, Part, Shot, ShotVoice};
use crate::{db_to_linear, Inputs, Synth};
use std::cell::UnsafeCell;
use std::sync::atomic::{fence, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Master,
    Music,
    Engine,
    Sfx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    BlowOff,
    NitrousTrigger,
    NitrousEmpty,
}

pub struct Track {
    pub frames: Vec<[i16; 2]>,
}

#[allow(clippy::large_enum_variant)]
pub enum Command {
    Beep { hz: f32, sec: f32, amp: f32, decay: f32 },
    Shot(Shot),
    Track { id: u16, track: Arc<Track> },
    PlayTrack { id: u16, from_sec: f32, lead_in_sec: f32, body_sec: f32 },
    StopMusic,
    BusDb { bus: Bus, db: f32 },
    BusMute { bus: Bus, mute: bool },
    Cue { voice: usize, cue: Cue },
    Engine { voice: usize, synth: Box<Synth> },
}

pub const ENGINES: usize = 8;
pub const LAYERS_PER_CAR: usize = 12;
pub const LAYERS: usize = ENGINES * LAYERS_PER_CAR;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EngineFrame {
    pub inputs: Inputs,
    pub volume_db: f64,
    pub silent: bool,
}

const WORDS: usize = 7;
const LAYER_WORDS: usize = 7;

impl PartialEq for Inputs {
    fn eq(&self, o: &Inputs) -> bool {
        self.to_words() == o.to_words()
            && self.bov == o.bov
            && self.nitrous_trigger == o.nitrous_trigger
            && self.nitrous_empty == o.nitrous_empty
    }
}

impl Inputs {
    fn to_words(self) -> [u64; 6] {
        let flags = self.shift_cut as u64 | (self.fuel_cut as u64) << 1 | (self.limiting as u64) << 2 | (self.antilag as u64) << 3 | (self.nitrous_on as u64) << 4;
        [self.rpm.to_bits(), self.throttle.to_bits(), self.boost.to_bits(), self.turbo_spin.to_bits(), self.wheel_speed.to_bits(), flags]
    }
}

impl EngineFrame {
    fn to_words(self) -> [u64; WORDS] {
        let w = self.inputs.to_words();
        [w[0], w[1], w[2], w[3], w[4], w[5] | (self.silent as u64) << 5, self.volume_db.to_bits()]
    }

    fn from_words(w: [u64; WORDS]) -> EngineFrame {
        let bit = |n: u32| w[5] >> n & 1 == 1;
        let inputs = Inputs {
            rpm: f64::from_bits(w[0]),
            throttle: f64::from_bits(w[1]),
            boost: f64::from_bits(w[2]),
            turbo_spin: f64::from_bits(w[3]),
            wheel_speed: f64::from_bits(w[4]),
            shift_cut: bit(0),
            fuel_cut: bit(1),
            limiting: bit(2),
            antilag: bit(3),
            nitrous_on: bit(4),
            ..Default::default()
        };
        EngineFrame { inputs, volume_db: f64::from_bits(w[6]), silent: bit(5) }
    }
}

impl LayerFrame {
    fn to_words(self) -> [u64; LAYER_WORDS] {
        let pair = |a: f32, b: f32| a.to_bits() as u64 | (b.to_bits() as u64) << 32;
        let [one, two] = self.peaks;
        [
            pair(self.amp, self.hz),
            pair(self.q, self.grain_hz),
            pair(self.grain_attack_ms, self.grain_release_ms),
            pair(self.pan, one.hz),
            pair(one.db, one.q),
            pair(two.hz, two.db),
            pair(two.q, 0.0),
        ]
    }

    fn from_words(w: [u64; LAYER_WORDS]) -> LayerFrame {
        let (low, high) = (|x: u64| f32::from_bits(x as u32), |x: u64| f32::from_bits((x >> 32) as u32));
        let peaks = [Peak { hz: high(w[3]), db: low(w[4]), q: high(w[4]) }, Peak { hz: low(w[5]), db: high(w[5]), q: low(w[6]) }];
        LayerFrame { amp: low(w[0]), hz: high(w[0]), q: low(w[1]), grain_hz: high(w[1]), grain_attack_ms: low(w[2]), grain_release_ms: high(w[2]), pan: low(w[3]), peaks }
    }
}

pub struct Slot {
    seq: AtomicU64,
    engines: [[AtomicU64; WORDS]; ENGINES],
    layers: [[AtomicU64; LAYER_WORDS]; LAYERS],
    muffle_hz: AtomicU32,
}

fn store<const N: usize>(to: &[AtomicU64; N], words: [u64; N]) {
    for (a, w) in to.iter().zip(words) {
        a.store(w, Ordering::Relaxed);
    }
}

fn load<const N: usize>(from: &[AtomicU64; N]) -> [u64; N] {
    std::array::from_fn(|i| from[i].load(Ordering::Relaxed))
}

impl Slot {
    pub fn new() -> Slot {
        let zero = |_| AtomicU64::new(0);
        Slot { seq: AtomicU64::new(0), engines: std::array::from_fn(|_| std::array::from_fn(zero)), layers: std::array::from_fn(|_| std::array::from_fn(zero)), muffle_hz: AtomicU32::new(0) }
    }

    fn muffle(&self, hz: f32) {
        self.muffle_hz.store(hz.to_bits(), Ordering::Relaxed);
    }

    fn muffle_hz(&self) -> f32 {
        f32::from_bits(self.muffle_hz.load(Ordering::Relaxed))
    }

    fn write(&self, engines: &[EngineFrame; ENGINES], layers: &[LayerFrame; LAYERS]) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        for (to, f) in self.engines.iter().zip(engines) {
            store(to, f.to_words());
        }
        for (to, f) in self.layers.iter().zip(layers) {
            store(to, f.to_words());
        }
        self.seq.store(s + 2, Ordering::Release);
    }

    pub fn read(&self) -> Option<([EngineFrame; ENGINES], [LayerFrame; LAYERS])> {
        for _ in 0..4 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == 0 {
                return None;
            }
            if s1 & 1 == 1 {
                continue;
            }
            let engines = std::array::from_fn(|i| EngineFrame::from_words(load(&self.engines[i])));
            let layers = std::array::from_fn(|i| LayerFrame::from_words(load(&self.layers[i])));
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                return Some((engines, layers));
            }
        }
        None
    }
}

pub struct SlotWriter(Arc<Slot>);

impl SlotWriter {
    pub fn write(&mut self, engines: &[EngineFrame; ENGINES], layers: &[LayerFrame; LAYERS]) {
        self.0.write(engines, layers);
    }

    pub fn muffle(&mut self, hz: f32) {
        self.0.muffle(hz);
    }
}

pub fn silent_frames() -> [EngineFrame; ENGINES] {
    [EngineFrame { silent: true, ..Default::default() }; ENGINES]
}

pub fn silent_layers() -> [LayerFrame; LAYERS] {
    [LayerFrame::default(); LAYERS]
}

pub fn slot() -> (SlotWriter, Arc<Slot>) {
    let s = Arc::new(Slot::new());
    (SlotWriter(s.clone()), s)
}

impl Default for Slot {
    fn default() -> Slot {
        Slot::new()
    }
}

const RING_CAPACITY: usize = 256;

struct Ring<T> {
    cells: Box<[UnsafeCell<Option<T>>]>,
    head: AtomicUsize,
    tail: AtomicUsize,
}

// SAFETY: `Sender` and `Receiver` are the only handles, each needs `&mut` to use, and head/tail hand cells over with acquire/release.
unsafe impl<T: Send> Sync for Ring<T> {}
unsafe impl<T: Send> Send for Ring<T> {}

pub struct Sender<T>(Arc<Ring<T>>);
pub struct Receiver<T>(Arc<Ring<T>>);

pub fn ring<T: Send>() -> (Sender<T>, Receiver<T>) {
    let r = Arc::new(Ring { cells: (0..RING_CAPACITY).map(|_| UnsafeCell::new(None)).collect(), head: AtomicUsize::new(0), tail: AtomicUsize::new(0) });
    (Sender(r.clone()), Receiver(r))
}

impl<T> Sender<T> {
    pub fn push(&mut self, v: T) -> Result<(), T> {
        let r = &*self.0;
        let t = r.tail.load(Ordering::Relaxed);
        if t - r.head.load(Ordering::Acquire) == RING_CAPACITY {
            return Err(v);
        }
        unsafe { *r.cells[t % RING_CAPACITY].get() = Some(v) };
        r.tail.store(t + 1, Ordering::Release);
        Ok(())
    }
}

impl<T> Receiver<T> {
    pub fn pop(&mut self) -> Option<T> {
        let r = &*self.0;
        let h = r.head.load(Ordering::Relaxed);
        if h == r.tail.load(Ordering::Acquire) {
            return None;
        }
        let v = unsafe { (*r.cells[h % RING_CAPACITY].get()).take() };
        r.head.store(h + 1, Ordering::Release);
        v
    }
}

const SHOTS: usize = 16;
const BEEP_PRIORITY: u8 = 2;
const VOICES: usize = 3;
const FADE_FRAMES: usize = 256;
const TRACKS: usize = 64;
const BLOCK: usize = 512;
const I16_TO_UNIT: f32 = 1.0 / 32768.0;

fn beep(hz: f32, sec: f32, amp: f32, decay: f32) -> Shot {
    let mut shot = Shot { gain: 1.0, priority: BEEP_PRIORITY, ..Default::default() };
    shot.parts[0] = Part { tone_hz: hz, length_s: sec, tone_amp: amp, decay, ..Default::default() };
    shot
}

#[derive(Clone, Default)]
struct MusicVoice {
    track: Option<Arc<Track>>,
    pos: usize,
    fade_left: Option<usize>,
    wait_frames: usize,
    body_end_frame: usize,
}

#[derive(Debug, PartialEq)]
struct Seam {
    wait_frames: usize,
    start_frame: usize,
}

fn seam_start(old: &MusicVoice, lead: usize, body: usize, len: usize) -> Option<Seam> {
    if old.track.is_none() || old.fade_left.is_some() {
        return None;
    }
    let to_handoff = old.body_end_frame as i64 + old.wait_frames as i64 - old.pos as i64;
    let start = lead as i64 - to_handoff;
    match start {
        s if s >= 0 && (s as usize) < len => Some(Seam { wait_frames: 0, start_frame: s as usize }),
        s if s < 0 && -s <= body as i64 => Some(Seam { wait_frames: (-s) as usize, start_frame: 0 }),
        _ => None,
    }
}

impl MusicVoice {
    fn fade_out(&mut self) {
        if self.wait_frames > 0 {
            *self = MusicVoice::default();
        } else if self.track.is_some() && self.fade_left.is_none() {
            self.fade_left = Some(FADE_FRAMES);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Fader {
    now: f32,
    target: f32,
    step: f32,
}

impl Fader {
    pub(crate) fn aim(&mut self, target: f32) {
        if target != self.target {
            self.target = target;
            self.step = (target - self.now) / FADE_FRAMES as f32;
        }
    }

    pub(crate) fn next(&mut self) -> f32 {
        let left = self.target - self.now;
        self.now = if left.abs() <= self.step.abs() * 1.5 { self.target } else { self.now + self.step };
        self.now
    }

    pub(crate) fn is_silent(&self) -> bool {
        self.now == 0.0 && self.target == 0.0
    }
}

pub struct Mixer {
    rate: f64,
    synths: [Option<Box<Synth>>; ENGINES],
    frames: [EngineFrame; ENGINES],
    engine_faders: [Fader; ENGINES],
    cues: [[bool; 3]; ENGINES],
    shots: [ShotVoice; SHOTS],
    shots_started: u64,
    noise: Noise,
    layers: [LayerVoice; LAYERS],
    layer_frames: [LayerFrame; LAYERS],
    muffle: Muffle,
    limiter: Limiter,
    voices: [MusicVoice; VOICES],
    tracks: Vec<Option<Arc<Track>>>,
    db: [f32; 4],
    mute: [bool; 4],
    scratch: [[f32; 2]; BLOCK],
    mono: [f32; BLOCK],
    commands: Receiver<Command>,
    slot: Arc<Slot>,
}

fn bus_index(b: Bus) -> usize {
    b as usize
}

impl Mixer {
    pub fn new(rate: f64, commands: Receiver<Command>, slot: Arc<Slot>) -> Mixer {
        Mixer {
            rate,
            synths: std::array::from_fn(|_| None),
            frames: silent_frames(),
            engine_faders: [Fader::default(); ENGINES],
            cues: [[false; 3]; ENGINES],
            shots: [ShotVoice::default(); SHOTS],
            shots_started: 0,
            noise: Noise::new(LAYERS as u32 + 1),
            layers: std::array::from_fn(|i| LayerVoice::new(i as u32 + 1)),
            layer_frames: silent_layers(),
            muffle: Muffle::default(),
            limiter: Limiter::new(rate),
            voices: Default::default(),
            tracks: vec![None; TRACKS],
            db: [0.0; 4],
            mute: [false; 4],
            scratch: [[0.0; 2]; BLOCK],
            mono: [0.0; BLOCK],
            commands,
            slot,
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    fn apply(&mut self, c: Command) {
        match c {
            Command::Beep { hz, sec, amp, decay } => self.start(&beep(hz, sec, amp, decay)),
            Command::Shot(shot) => self.start(&shot),
            Command::Track { id, track } => {
                if let Some(t) = self.tracks.get_mut(id as usize) {
                    *t = Some(track);
                }
            }
            Command::PlayTrack { id, from_sec, lead_in_sec, body_sec } => {
                let Some(Some(track)) = self.tracks.get(id as usize) else { return };
                let frames = |sec: f32| (sec.max(0.0) as f64 * self.rate).round() as usize;
                let (lead, body) = (frames(lead_in_sec), frames(body_sec));
                let Seam { wait_frames, start_frame: pos } = seam_start(&self.voices[0], lead, body, track.frames.len()).unwrap_or_else(|| {
                    self.voices.iter_mut().for_each(MusicVoice::fade_out);
                    Seam { wait_frames: 0, start_frame: frames(from_sec) }
                });
                self.voices.rotate_right(1);
                self.voices[0] = MusicVoice { track: Some(track.clone()), pos, fade_left: None, wait_frames, body_end_frame: lead + body };
            }
            Command::StopMusic => self.voices.iter_mut().for_each(MusicVoice::fade_out),
            Command::BusDb { bus, db } => self.db[bus_index(bus)] = db,
            Command::BusMute { bus, mute } => self.mute[bus_index(bus)] = mute,
            Command::Cue { voice, cue } => {
                if let Some(c) = self.cues.get_mut(voice) {
                    c[cue as usize] = true;
                }
            }
            Command::Engine { voice, synth } => {
                if let Some(s) = self.synths.get_mut(voice) {
                    *s = Some(synth);
                }
            }
        }
    }

    fn start(&mut self, shot: &Shot) {
        self.shots_started += 1;
        shot::start(&mut self.shots, shot, self.shots_started, self.rate, &mut self.noise);
    }

    fn gain(&self, b: Bus) -> f32 {
        let i = bus_index(b);
        if self.mute[i] {
            0.0
        } else {
            db_to_linear(self.db[i] as f64) as f32
        }
    }

    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        while let Some(c) = self.commands.pop() {
            self.apply(c);
        }
        if let Some((engines, layers)) = self.slot.read() {
            (self.frames, self.layer_frames) = (engines, layers);
        }
        self.muffle.aim(self.slot.muffle_hz(), self.rate);
        for chunk in out.chunks_mut(BLOCK) {
            self.block(chunk);
        }
    }

    pub fn wait(&mut self, seconds: f64) {
        self.shots.iter_mut().for_each(|shot| shot.wait(seconds));
        self.render(&mut []);
    }

    fn block(&mut self, out: &mut [[f32; 2]]) {
        let n = out.len();
        out.iter_mut().for_each(|f| *f = [0.0; 2]);
        let (master, music, engine, sfx) = (self.gain(Bus::Master), self.gain(Bus::Music), self.gain(Bus::Engine), self.gain(Bus::Sfx));
        for v in 0..ENGINES {
            let frame = self.frames[v];
            let bov = std::mem::take(&mut self.cues[v][Cue::BlowOff as usize]);
            let nitrous_trigger = std::mem::take(&mut self.cues[v][Cue::NitrousTrigger as usize]);
            let nitrous_empty = std::mem::take(&mut self.cues[v][Cue::NitrousEmpty as usize]);
            let volume = db_to_linear(frame.volume_db) as f32 * engine;
            let fader = &mut self.engine_faders[v];
            fader.aim(if frame.silent || !volume.is_finite() { 0.0 } else { volume });
            let Some(synth) = self.synths[v].as_mut() else { continue };
            if fader.is_silent() {
                continue;
            }
            let inp = if frame.silent { frame.inputs } else { Inputs { bov, nitrous_trigger, nitrous_empty, ..frame.inputs } };
            synth.fill(&mut self.scratch, n, &inp);
            for (o, s) in out.iter_mut().zip(&self.scratch) {
                let g = fader.next();
                o[0] += s[0] * g;
                o[1] += s[1] * g;
            }
        }
        for (layer, frame) in self.layers.iter_mut().zip(&self.layer_frames) {
            layer.add_to(frame, out, sfx, self.rate);
        }
        let muffled = self.muffle.is_on();
        if muffled {
            for shot in self.shots.iter_mut().filter(|s| s.outside) {
                shot.add_to(out, &mut self.mono, sfx);
            }
            self.muffle.apply(out);
        }
        for shot in self.shots.iter_mut().filter(|s| !(muffled && s.outside)) {
            shot.add_to(out, &mut self.mono, sfx);
        }
        for v in self.voices.iter_mut() {
            let Some(t) = &v.track else { continue };
            let skip = v.wait_frames.min(n);
            v.wait_frames -= skip;
            let room = n - skip;
            let mut take = t.frames.len().saturating_sub(v.pos).min(room);
            if let Some(f) = v.fade_left {
                take = take.min(f);
            }
            for (i, (o, s)) in out[skip..].iter_mut().zip(&t.frames[v.pos.min(t.frames.len())..]).take(take).enumerate() {
                let g = v.fade_left.map_or(music, |f| music * (f - i) as f32 / FADE_FRAMES as f32) * I16_TO_UNIT;
                o[0] += s[0] as f32 * g;
                o[1] += s[1] as f32 * g;
            }
            v.pos += take;
            v.fade_left = v.fade_left.map(|f| f - take);
            if take < room || v.fade_left == Some(0) {
                *v = MusicVoice::default();
            }
        }
        for o in out.iter_mut() {
            *o = self.limiter.limit([o[0] * master, o[1] * master]).map(to_sample);
        }
    }
}

fn to_sample(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SynthConfig;

    fn mixer() -> (Sender<Command>, Arc<Slot>, Mixer) {
        let (tx, rx) = ring();
        let slot = Arc::new(Slot::new());
        (tx, slot.clone(), Mixer::new(22050.0, rx, slot))
    }

    fn pcm(level: f32) -> [i16; 2] {
        [(level * 32768.0) as i16; 2]
    }

    fn peak(out: &[[f32; 2]]) -> f32 {
        out.iter().map(|f| f[0].abs()).fold(0.0, f32::max)
    }

    #[test]
    fn inputs_differing_only_in_a_cue_are_not_equal() {
        let base = Inputs { rpm: 3000.0, ..Default::default() };
        assert_ne!(base, Inputs { bov: true, ..base });
        assert_ne!(base, Inputs { nitrous_trigger: true, ..base });
        assert_ne!(base, Inputs { nitrous_empty: true, ..base });
    }

    #[test]
    fn slot_returns_what_was_written() {
        let s = Slot::new();
        assert_eq!(s.read(), None);
        let mut frames = silent_frames();
        for (i, f) in frames.iter_mut().enumerate() {
            *f = EngineFrame { inputs: Inputs { rpm: 1000.0 + i as f64 * 500.0, nitrous_on: i % 2 == 0, limiting: i % 2 == 1, ..Default::default() }, volume_db: -12.0 + i as f64, silent: i % 3 == 0 };
        }
        let layers = std::array::from_fn(|i| LayerFrame { amp: i as f32, hz: 100.0 + i as f32, q: 1.5, grain_hz: 7.0 * i as f32, grain_attack_ms: 12.0, grain_release_ms: 40.0 + i as f32, pan: -0.5, peaks: [Peak { hz: 700.0, db: i as f32, q: 1.0 }, Peak { hz: 1900.0, db: -6.0, q: 0.7 }] });
        s.write(&frames, &layers);
        assert_eq!(s.read(), Some((frames, layers)), "every engine and layer survives the hand-off");
    }

    #[test]
    fn the_last_voice_slot_renders() {
        let cfg = SynthConfig::default();
        let (mut tx, slot, mut m) = mixer();
        let voice = ENGINES - 1;
        tx.push(Command::Engine { voice, synth: Box::new(Synth::new(&cfg, 22050.0)) }).ok();
        let mut frames = silent_frames();
        frames[voice] = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db: 0.0, silent: false };
        slot.write(&frames, &silent_layers());
        let mut out = vec![[0.0; 2]; 2048];
        m.render(&mut out);
        assert!(peak(&out) > 0.0, "the highest engine voice index is rendered");
    }

    #[test]
    fn ring_keeps_order_and_refuses_when_full() {
        let (mut tx, mut rx) = ring();
        assert_eq!(rx.pop(), None::<u32>);
        for i in 0..RING_CAPACITY as u32 {
            tx.push(i).unwrap();
        }
        assert_eq!(tx.push(999), Err(999));
        assert_eq!(rx.pop(), Some(0));
        tx.push(999).unwrap();
        let rest: Vec<u32> = std::iter::from_fn(|| rx.pop()).collect();
        assert_eq!(rest.len(), RING_CAPACITY);
        assert_eq!(rest.last(), Some(&999));
    }

    #[test]
    fn ring_crosses_threads_in_order() {
        let (mut tx, mut rx) = ring();
        let h = std::thread::spawn(move || {
            for i in 0..10_000u32 {
                while tx.push(i).is_err() {
                    std::thread::yield_now();
                }
            }
        });
        let mut next = 0;
        while next < 10_000 {
            if let Some(v) = rx.pop() {
                assert_eq!(v, next);
                next += 1;
            }
        }
        h.join().unwrap();
    }

    #[test]
    fn a_beep_sounds_then_ends_and_the_sfx_bus_scales_it() {
        let (mut tx, _slot, mut m) = mixer();
        let mut out = vec![[0.0; 2]; 4096];
        tx.push(Command::Beep { hz: 880.0, sec: 0.05, amp: 1.0, decay: 0.0 }).ok();
        m.render(&mut out);
        assert!(peak(&out[..1000]) > 0.5);
        assert_eq!(peak(&out[2000..]), 0.0);
        tx.push(Command::BusDb { bus: Bus::Sfx, db: -20.0 }).ok();
        tx.push(Command::Beep { hz: 880.0, sec: 0.05, amp: 1.0, decay: 0.0 }).ok();
        m.render(&mut out);
        assert!(peak(&out[..1000]) < 0.2);
    }

    #[test]
    fn music_plays_from_its_offset_and_stops_at_the_end() {
        let (mut tx, _slot, mut m) = mixer();
        let frames = (0..1000).map(|i| pcm(i as f32 / 1000.0)).collect();
        tx.push(Command::Track { id: 3, track: Arc::new(Track { frames }) }).ok();
        tx.push(Command::PlayTrack { id: 3, from_sec: 500.0 / 22050.0, lead_in_sec: 0.0, body_sec: 0.0 }).ok();
        let mut out = vec![[0.0; 2]; 1000];
        m.render(&mut out);
        assert!((out[0][0] - 0.5).abs() < 0.01);
        assert_eq!(out[600][0], 0.0);
    }

    const R: usize = 22050;

    fn music_mixer() -> (Sender<Command>, Mixer) {
        let (mut tx, _slot, m) = mixer();
        for (id, at, v) in [(0, 3 * R, 0.25), (1, R, 0.5)] {
            let mut frames = vec![[0; 2]; 4 * R];
            frames[at] = pcm(v);
            tx.push(Command::Track { id, track: Arc::new(Track { frames }) }).ok();
        }
        (tx, m)
    }

    fn play(id: u16, from_sec: f32) -> Command {
        Command::PlayTrack { id, from_sec, lead_in_sec: 1.0, body_sec: 2.0 }
    }

    fn seam_after(played: usize) -> Vec<(usize, f32)> {
        let (mut tx, mut m) = music_mixer();
        tx.push(play(0, 0.0)).ok();
        m.render(&mut vec![[0.0; 2]; played]);
        tx.push(play(1, 0.3)).ok();
        let mut out = vec![[0.0; 2]; 4 * R];
        m.render(&mut out);
        out.iter().enumerate().filter(|(_, f)| f[0] != 0.0).map(|(i, f)| (i, f[0])).collect()
    }

    #[test]
    fn a_late_segment_skips_into_its_intro_to_meet_the_old_tail_on_the_sample() {
        assert_eq!(seam_after(R * 5 / 2), vec![(R / 2, 0.75)]);
    }

    #[test]
    fn an_early_segment_waits_to_meet_the_old_tail_on_the_sample() {
        assert_eq!(seam_after(R / 2), vec![(R * 5 / 2, 0.75)]);
    }

    fn steady_music_mixer() -> (Sender<Command>, Mixer) {
        let (mut tx, _slot, m) = mixer();
        for (id, v) in [(0, 0.25), (1, 0.5)] {
            tx.push(Command::Track { id, track: Arc::new(Track { frames: vec![pcm(v); 4 * R] }) }).ok();
        }
        (tx, m)
    }

    #[test]
    fn a_tail_plays_to_its_end_when_sound_runs_behind_the_games_clock() {
        let (mut tx, mut m) = steady_music_mixer();
        tx.push(play(0, 0.0)).ok();
        m.render(&mut vec![[0.0; 2]; R / 2]);
        tx.push(play(1, 0.0)).ok();
        m.render(&mut vec![[0.0; 2]; 2 * R]);
        tx.push(play(1, 0.0)).ok();
        let mut out = vec![[0.0; 2]; 2 * R];
        m.render(&mut out);
        assert_eq!(out[3 * R / 2 - 1][0], 0.75, "the first segment's tail still sounds under the second");
        assert_eq!(out[3 * R / 2][0], 1.0, "the third takes over from the tail on the sample");
    }

    #[test]
    fn a_segment_still_waiting_for_its_seam_never_sounds_once_music_stops() {
        let (mut tx, mut m) = steady_music_mixer();
        tx.push(play(0, 0.0)).ok();
        m.render(&mut vec![[0.0; 2]; R / 2]);
        tx.push(play(1, 0.0)).ok();
        tx.push(Command::StopMusic).ok();
        let mut out = vec![[0.0; 2]; 4 * R];
        m.render(&mut out);
        assert_eq!(peak(&out[FADE_FRAMES..]), 0.0);
    }

    #[test]
    fn a_segment_asked_for_after_the_handoff_starts_inside_its_loop_still_in_step() {
        let old = |pos| MusicVoice { track: Some(Arc::new(Track { frames: vec![] })), pos, body_end_frame: 3 * R, ..Default::default() };
        assert_eq!(seam_start(&old(3 * R + 100), R, 2 * R, 4 * R), Some(Seam { wait_frames: 0, start_frame: R + 100 }));
        assert_eq!(seam_start(&old(0), R, R, 4 * R), None, "more than a whole loop early");
        assert_eq!(seam_start(&MusicVoice::default(), R, 2 * R, 4 * R), None);
    }

    #[test]
    fn with_nothing_to_line_up_with_it_uses_the_games_estimate_and_fades_the_rest() {
        let (mut tx, mut m) = music_mixer();
        tx.push(play(1, 0.5)).ok();
        let mut out = vec![[0.0; 2]; 4 * R];
        m.render(&mut out);
        assert_eq!(out.iter().position(|f| f[0] != 0.0), Some(R / 2));
        let mut out = vec![[0.0; 2]; 4 * R];
        tx.push(play(0, 0.0)).ok();
        tx.push(play(1, 0.0)).ok();
        tx.push(play(0, 0.0)).ok();
        m.render(&mut out);
        assert!(out.iter().all(|f| f[0] <= 0.5), "the segments it replaces are gone");
    }

    #[test]
    fn stopping_music_fades_to_silence() {
        let (mut tx, _slot, mut m) = mixer();
        tx.push(Command::Track { id: 0, track: Arc::new(Track { frames: vec![pcm(0.25); R] }) }).ok();
        tx.push(play(0, 0.0)).ok();
        m.render(&mut vec![[0.0; 2]; 512]);
        tx.push(Command::StopMusic).ok();
        let mut out = vec![[0.0; 2]; 1024];
        m.render(&mut out);
        assert!(out[0][0] > 0.0 && out[0][0] <= 0.25);
        assert_eq!(peak(&out[FADE_FRAMES..]), 0.0);
    }

    #[test]
    fn muting_a_bus_silences_it_and_master_mutes_everything() {
        let (mut tx, _slot, mut m) = mixer();
        tx.push(Command::BusMute { bus: Bus::Master, mute: true }).ok();
        tx.push(Command::Beep { hz: 880.0, sec: 0.05, amp: 1.0, decay: 0.0 }).ok();
        let mut out = vec![[0.0; 2]; 512];
        m.render(&mut out);
        assert_eq!(peak(&out), 0.0);
    }

    #[test]
    fn a_nan_bus_level_never_reaches_the_device_as_nan() {
        let (mut tx, _slot, mut m) = mixer();
        tx.push(Command::BusDb { bus: Bus::Master, db: f32::NAN }).ok();
        tx.push(Command::Beep { hz: 880.0, sec: 0.05, amp: 1.0, decay: 0.0 }).ok();
        let mut out = vec![[0.0; 2]; 512];
        m.render(&mut out);
        assert!(out.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    }

    #[test]
    fn engine_is_silent_until_a_synth_and_a_live_frame_arrive() {
        let (mut tx, slot, mut m) = mixer();
        let mut out = vec![[0.0; 2]; 2048];
        let mut frames = silent_frames();
        let frame = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db: 0.0, silent: false };
        frames[0] = frame;
        slot.write(&frames, &silent_layers());
        m.render(&mut out);
        assert_eq!(peak(&out), 0.0);
        tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&SynthConfig::default(), 22050.0)) }).ok();
        m.render(&mut out);
        assert!(peak(&out) > 0.0);
        frames[0] = EngineFrame { silent: true, ..frame };
        slot.write(&frames, &silent_layers());
        m.render(&mut out);
        assert_eq!(peak(&out[FADE_FRAMES..]), 0.0);
    }

    #[test]
    fn an_engine_fades_out_and_back_in_instead_of_clicking() {
        let frame = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db: -20.0, silent: false };
        let play = |silences: &[bool]| {
            let (mut tx, slot, mut m) = mixer();
            tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&SynthConfig::default(), 22050.0)) }).ok();
            let mut out = vec![[0.0; 2]; 2048];
            for &silent in silences {
                let mut frames = silent_frames();
                frames[0] = EngineFrame { silent, ..frame };
                slot.write(&frames, &silent_layers());
                m.render(&mut out);
            }
            out
        };
        let (steady, stopping, back) = (play(&[false, false]), play(&[false, true]), play(&[false, true, false]));
        let loud = peak(&steady);
        for i in 0..FADE_FRAMES {
            let left = 1.0 - (i + 1) as f32 / FADE_FRAMES as f32;
            assert!((stopping[i][0] - steady[i][0] * left).abs() < loud * 0.01, "sample {i}");
            assert!(back[i][0].abs() <= loud * (1.1 - left), "sample {i}");
        }
        assert_eq!(peak(&stopping[FADE_FRAMES..]), 0.0);
        assert!(peak(&back[FADE_FRAMES..]) > loud * 0.5);
    }

    #[test]
    fn the_engine_bus_fades_to_a_new_level_or_mute_instead_of_stepping() {
        let frame = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db: -20.0, silent: false };
        let play = |change: Option<Command>| {
            let (mut tx, slot, mut m) = mixer();
            tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&SynthConfig::default(), 22050.0)) }).ok();
            let mut frames = silent_frames();
            frames[0] = frame;
            slot.write(&frames, &silent_layers());
            let mut out = vec![[0.0; 2]; 2048];
            m.render(&mut out);
            change.map(|c| tx.push(c).ok());
            m.render(&mut out);
            out
        };
        let steady = play(None);
        let loud = peak(&steady);
        let quieter = [(Command::BusDb { bus: Bus::Engine, db: -20.0 }, 0.1), (Command::BusMute { bus: Bus::Engine, mute: true }, 0.0)];
        for (change, left) in quieter {
            let out = play(Some(change));
            for i in 0..FADE_FRAMES {
                let g = 1.0 + (left - 1.0) * (i + 1) as f32 / FADE_FRAMES as f32;
                assert!((out[i][0] - steady[i][0] * g).abs() < loud * 0.01, "sample {i}");
            }
            assert!((peak(&out[FADE_FRAMES..]) - peak(&steady[FADE_FRAMES..]) * left).abs() < loud * 0.01);
        }
    }

    #[test]
    fn an_engine_with_a_bad_volume_sounds_again_once_it_is_good() {
        let (mut tx, slot, mut m) = mixer();
        tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&SynthConfig::default(), 22050.0)) }).ok();
        let mut out = vec![[0.0; 2]; 1024];
        for volume_db in [f64::NAN, -20.0] {
            let mut frames = silent_frames();
            frames[0] = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db, silent: false };
            slot.write(&frames, &silent_layers());
            m.render(&mut out);
        }
        assert!(peak(&out) > 0.0);
    }

    #[test]
    fn a_cue_fires_on_exactly_one_render() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, engine_noise_level: 0.0, ..Default::default() };
        let render = |cue: bool| {
            let (mut tx, slot, mut m) = mixer();
            tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&cfg, 22050.0)) }).ok();
            if cue {
                tx.push(Command::Cue { voice: 0, cue: Cue::BlowOff }).ok();
            }
            let mut frames = silent_frames();
            frames[0] = EngineFrame { inputs: Inputs { rpm: 3000.0, boost: 1.0, ..Default::default() }, ..Default::default() };
            slot.write(&frames, &silent_layers());
            let (mut a, mut b) = (vec![[0.0; 2]; 512], vec![[0.0; 2]; 512]);
            m.render(&mut a);
            m.render(&mut b);
            (a, b)
        };
        let (with_a, with_b) = render(true);
        let (without_a, without_b) = render(false);
        assert_ne!(with_a, without_a);
        assert_ne!(with_b, without_b);
    }

    #[test]
    fn two_voices_render_as_the_sum_of_each_engine() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, ..Default::default() };
        let frame = |rpm: f64| EngineFrame { inputs: Inputs { rpm, throttle: 1.0, ..Default::default() }, volume_db: -20.0, silent: false };
        let render = |voices: &[(usize, f64)]| {
            let (mut tx, slot, mut m) = mixer();
            let mut frames = silent_frames();
            for &(v, rpm) in voices {
                tx.push(Command::Engine { voice: v, synth: Box::new(Synth::new(&cfg, 22050.0)) }).ok();
                frames[v] = frame(rpm);
            }
            slot.write(&frames, &silent_layers());
            let mut out = vec![[0.0; 2]; 2048];
            m.render(&mut out);
            out
        };
        let (a, b, both) = (render(&[(0, 2500.0)]), render(&[(1, 5000.0)]), render(&[(0, 2500.0), (1, 5000.0)]));
        assert!(peak(&a) > 0.0 && peak(&b) > 0.0);
        for i in 0..both.len() {
            assert!((both[i][0] - (a[i][0] + b[i][0])).abs() < 1e-5, "sample {i}");
        }
        let silent_first = |voices: &[(usize, f64)], silent: usize| {
            let (mut tx, slot, mut m) = mixer();
            let mut frames = silent_frames();
            for &(v, rpm) in voices {
                tx.push(Command::Engine { voice: v, synth: Box::new(Synth::new(&cfg, 22050.0)) }).ok();
                frames[v] = frame(rpm);
            }
            frames[silent].silent = true;
            slot.write(&frames, &silent_layers());
            let mut out = vec![[0.0; 2]; 2048];
            m.render(&mut out);
            out
        };
        assert_eq!(silent_first(&[(0, 2500.0), (1, 5000.0)], 0), b);
        assert_eq!(silent_first(&[(0, 2500.0), (1, 5000.0)], 1), a);
    }

    #[test]
    fn a_cue_fires_on_only_its_own_voice() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, engine_noise_level: 0.0, ..Default::default() };
        let render = |cue_voice: usize| {
            let (mut tx, slot, mut m) = mixer();
            for v in 0..2 {
                tx.push(Command::Engine { voice: v, synth: Box::new(Synth::new(&cfg, 22050.0)) }).ok();
            }
            tx.push(Command::Cue { voice: cue_voice, cue: Cue::BlowOff }).ok();
            let mut frames = silent_frames();
            for v in 0..2 {
                frames[v] = EngineFrame { inputs: Inputs { rpm: 2500.0 + 1500.0 * v as f64, boost: 1.0, ..Default::default() }, volume_db: -30.0, ..Default::default() };
            }
            slot.write(&frames, &silent_layers());
            let mut out = vec![[0.0; 2]; 512];
            m.render(&mut out);
            out
        };
        let (first, second) = (render(0), render(1));
        assert_ne!(first, second, "the cue belongs to the voice that asked for it");
    }

    #[test]
    fn a_cue_raised_while_the_engine_is_silent_is_dropped_not_held() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, engine_noise_level: 0.0, ..Default::default() };
        let render_live_after_silence = |cue: bool| {
            let (mut tx, slot, mut m) = mixer();
            tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&cfg, 22050.0)) }).ok();
            slot.write(&silent_frames(), &silent_layers());
            if cue {
                tx.push(Command::Cue { voice: 0, cue: Cue::BlowOff }).ok();
            }
            let mut out = vec![[0.0; 2]; 512];
            m.render(&mut out);
            assert_eq!(peak(&out), 0.0);
            let mut frames = silent_frames();
            frames[0] = EngineFrame { inputs: Inputs { rpm: 3000.0, boost: 1.0, ..Default::default() }, ..Default::default() };
            slot.write(&frames, &silent_layers());
            m.render(&mut out);
            out
        };
        assert_eq!(render_live_after_silence(true), render_live_after_silence(false), "a blow-off raised while silent does not fire when the engine comes back");
    }

    fn tone(hz: f32) -> Shot {
        beep(hz, 0.5, 0.05, 0.0)
    }

    fn render(m: &mut Mixer, frames: usize) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; frames];
        m.render(&mut out);
        out
    }

    #[test]
    fn sounds_held_back_too_long_are_dropped_but_the_latest_press_and_everything_else_still_plays() {
        let (mut tx, slot, mut m) = mixer();
        let hold = |m: &mut Mixer, seconds: f64| (0..(seconds / 0.002) as usize).for_each(|_| m.wait(0.002));
        tx.push(Command::BusDb { bus: Bus::Sfx, db: -20.0 }).ok();
        for i in 0..10 {
            tx.push(Command::Shot(tone(300.0 + 50.0 * i as f32))).ok();
            tx.push(Command::Beep { hz: 700.0, sec: 0.5, amp: 0.5, decay: 0.0 }).ok();
            hold(&mut m, 0.1);
        }
        hold(&mut m, 1.0);
        assert_eq!(peak(&render(&mut m, 2048)), 0.0, "the backlog is gone");
        tx.push(Command::Beep { hz: 700.0, sec: 0.5, amp: 0.5, decay: 0.0 }).ok();
        hold(&mut m, 0.1);
        let press = peak(&render(&mut m, 2048));
        assert!((0.045..0.055).contains(&press), "{press}: one beep, at the level set while waiting");
        hold(&mut m, 1.0);
        assert!(peak(&render(&mut m, 2048)) > 0.045, "a sound already playing goes on");
        let mut layers = silent_layers();
        layers[0] = LayerFrame { amp: 0.5, hz: 1500.0, q: 1.0, ..Default::default() };
        slot.write(&silent_frames(), &layers);
        hold(&mut m, 1.0);
        render(&mut m, 22050);
        assert!(peak(&render(&mut m, 2048)) > 0.005);
    }

    #[test]
    fn a_beep_is_the_decaying_sine_it_asks_for() {
        let (mut tx, _slot, mut m) = mixer();
        tx.push(Command::Beep { hz: 880.0, sec: 0.1, amp: 0.5, decay: 12.0 }).ok();
        for (i, f) in render(&mut m, 2000).iter().enumerate() {
            let t = i as f64 / 22050.0;
            let want = (std::f64::consts::TAU * 880.0 * t).sin() * 0.5 * (-12.0 * t).exp();
            assert!((f[0] as f64 - want).abs() < 1e-6 && f[0] == f[1], "sample {i}");
        }
    }

    #[test]
    fn sixteen_shots_sound_together_and_a_ninth_does_not_cut_the_first() {
        let alone = |hz: f32| {
            let (mut tx, _slot, mut m) = mixer();
            tx.push(Command::Shot(tone(hz))).ok();
            render(&mut m, 4096)
        };
        let (mut tx, _slot, mut m) = mixer();
        let mut sum = vec![[0.0f32; 2]; 4096];
        for i in 0..SHOTS {
            let hz = 300.0 + 90.0 * i as f32;
            tx.push(Command::Shot(tone(hz))).ok();
            sum.iter_mut().zip(alone(hz)).for_each(|(s, f)| *s = [s[0] + f[0], s[1] + f[1]]);
        }
        let together = render(&mut m, 4096);
        assert!(together.iter().zip(&sum).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5));
    }

    #[test]
    fn a_shot_that_matters_is_heard_through_a_full_set_of_unimportant_ones() {
        let (mut tx, _slot, mut m) = mixer();
        for _ in 0..SHOTS {
            tx.push(Command::Shot(Shot { priority: 0, ..beep(300.0, 1.0, 0.001, 0.0) })).ok();
        }
        assert!(peak(&render(&mut m, 256)) < 0.1);
        tx.push(Command::Shot(Shot { priority: 1, ..beep(700.0, 1.0, 0.5, 0.0) })).ok();
        assert!(peak(&render(&mut m, 4096)) > 0.4);
    }

    #[test]
    fn layers_sound_on_the_effects_bus_and_stop_with_it() {
        let (mut tx, slot, mut m) = mixer();
        let mut layers = silent_layers();
        layers[LAYERS - 1] = LayerFrame { amp: 0.5, hz: 1500.0, q: 1.0, ..Default::default() };
        slot.write(&silent_frames(), &layers);
        assert!(peak(&render(&mut m, 4096)) > 0.05);
        tx.push(Command::BusMute { bus: Bus::Sfx, mute: true }).ok();
        assert_eq!(peak(&render(&mut m, 512)), 0.0);
    }

    #[test]
    fn an_overloaded_mix_is_limited_not_clipped() {
        let (mut tx, _slot, mut m) = mixer();
        for i in 0..SHOTS {
            tx.push(Command::Shot(beep(100.0 + 7.0 * i as f32, 1.0, 0.8, 0.0))).ok();
        }
        let out = render(&mut m, 22050);
        assert!(out.iter().flatten().all(|x| x.abs() <= 1.0));
        let flat = out[2205..].windows(2).filter(|w| w[0][0].abs() > 0.999 && w[1][0].abs() > 0.999).count();
        assert!(flat * 20 < out.len(), "{flat} samples stuck at the ceiling");
    }

    const DULL_HZ: f32 = 800.0;

    fn outside(hz: f32) -> Command {
        Command::Shot(Shot { outside: true, ..tone(hz) })
    }

    fn heard_with(cutoffs: &[f32], play: impl Fn(&mut Sender<Command>, &Slot)) -> Vec<[f32; 2]> {
        let (mut tx, slot, mut m) = mixer();
        play(&mut tx, &slot);
        let mut out = Vec::new();
        for &hz in cutoffs {
            slot.muffle(hz);
            out = render(&mut m, 2048);
        }
        out
    }

    fn sharpness(out: &[[f32; 2]]) -> f32 {
        let steps: f32 = out.windows(2).map(|w| (w[1][0] - w[0][0]).powi(2)).sum();
        steps / out.iter().map(|f| f[0] * f[0]).sum::<f32>()
    }

    fn everything_outside(tx: &mut Sender<Command>, slot: &Slot) {
        tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&SynthConfig::default(), 22050.0)) }).ok();
        let (mut frames, mut layers) = (silent_frames(), silent_layers());
        frames[0] = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db: -20.0, silent: false };
        layers[0] = LayerFrame { amp: 0.1, hz: 5000.0, q: 1.0, ..Default::default() };
        slot.write(&frames, &layers);
        tx.push(outside(5000.0)).ok();
    }

    #[test]
    fn muffling_dulls_engines_layers_and_shots_outside_the_car() {
        type Play = fn(&mut Sender<Command>, &Slot);
        let engine: Play = |tx, slot| {
            everything_outside(tx, slot);
            slot.write(&slot.read().unwrap().0, &silent_layers());
        };
        let layer: Play = |_, slot| {
            let mut layers = silent_layers();
            layers[3] = LayerFrame { amp: 0.1, hz: 3000.0, q: 0.5, ..Default::default() };
            slot.write(&silent_frames(), &layers);
        };
        for (what, play) in [("engine", engine), ("layer", layer)] {
            let (clear, dull) = (heard_with(&[0.0, 0.0], play), heard_with(&[DULL_HZ; 2], play));
            assert!(sharpness(&dull) < 0.5 * sharpness(&clear), "{what}");
        }
        let shot = |cutoff: f32| peak(&heard_with(&[cutoff; 2], |tx, _| _ = tx.push(outside(5000.0))));
        assert!(shot(DULL_HZ) < 0.1 * shot(0.0));
    }

    #[test]
    fn muffling_leaves_menus_messages_and_music_alone() {
        let play = |tx: &mut Sender<Command>, _: &Slot| {
            tx.push(Command::Track { id: 0, track: Arc::new(Track { frames: (0..R).map(|i| pcm(0.2 * (i as f32).sin())).collect() }) }).ok();
            tx.push(play(0, 0.0)).ok();
            tx.push(Command::Shot(tone(5000.0))).ok();
            tx.push(Command::Beep { hz: 4000.0, sec: 0.5, amp: 0.1, decay: 0.0 }).ok();
        };
        assert_eq!(heard_with(&[DULL_HZ; 2], play), heard_with(&[0.0; 2], play));
    }

    #[test]
    fn once_muffling_is_off_again_the_mix_is_bit_for_bit_what_it_always_was() {
        let never = heard_with(&[0.0; 3], everything_outside);
        assert_ne!(heard_with(&[0.0, 0.0, DULL_HZ], everything_outside), never);
        assert_eq!(heard_with(&[DULL_HZ, 0.0, 0.0], everything_outside), never);
        assert_eq!(heard_with(&[DULL_HZ, f32::NAN, f32::NAN], everything_outside), never);
    }

    #[test]
    fn muffling_eases_in_and_out_instead_of_clicking() {
        let play = |tx: &mut Sender<Command>, _: &Slot| _ = tx.push(outside(1200.0));
        let clear = heard_with(&[0.0; 2], play);
        let dull = heard_with(&[DULL_HZ; 2], play);
        let steepest = |out: &[[f32; 2]]| out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        for (cutoffs, from, to) in [([0.0, DULL_HZ], &clear, &dull), ([DULL_HZ, 0.0], &dull, &clear)] {
            let out = heard_with(&cutoffs, play);
            assert_ne!(&out, to);
            assert!((out[0][0] - from[0][0]).abs() < 0.02 * peak(&clear), "it starts where it was");
            assert!(out[FADE_FRAMES + 200..].iter().zip(&to[FADE_FRAMES + 200..]).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5), "and ends where it should");
            assert!(steepest(&out) <= 1.05 * steepest(&clear));
        }
    }
}

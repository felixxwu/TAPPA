//! The audio thread's side of the game: a latest-value slot for the engine, a command ring, and the mixer that renders both into device samples.
//!
//! Nothing here blocks or locks; the device callback (cpal, an AudioWorklet) only calls `Mixer::render`.

use crate::{db_to_linear, Inputs, Synth};
use std::cell::UnsafeCell;
use std::sync::atomic::{fence, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Master,
    Music,
    Engine,
    Sfx,
}

/// A one-shot engine sound; each command plays on exactly one render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    BlowOff,
    NitrousTrigger,
    NitrousEmpty,
}

/// Decoded music at the mixer's rate, shared and never changed after it is handed over.
pub struct Track {
    pub frames: Vec<[f32; 2]>,
}

pub enum Command {
    Beep { hz: f32, sec: f32, amp: f32, decay: f32 },
    Track { id: u16, track: Arc<Track> },
    /// Starts a song segment: an intro of `lead_in_sec`, the main loop of `body_sec`, then a tail that overlaps the next segment's intro.
    /// The mixer lines it up to the sample with the segment already playing; `from_sec` (the game's own estimate) is only used when nothing is.
    PlayTrack { id: u16, from_sec: f32, lead_in_sec: f32, body_sec: f32 },
    StopMusic,
    BusDb { bus: Bus, db: f32 },
    BusMute { bus: Bus, mute: bool },
    Cue(Cue),
    Engine(Box<Synth>),
}

/// The engine's state as the main thread last saw it: what the synth reads each render, plus how loud and whether paused.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EngineFrame {
    pub inputs: Inputs,
    pub volume_db: f64,
    pub silent: bool,
}

const WORDS: usize = 7;

impl PartialEq for Inputs {
    fn eq(&self, o: &Inputs) -> bool {
        self.to_words() == o.to_words()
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

/// A single-writer seqlock: the reader gets a whole frame or nothing, and never waits on the writer.
pub struct Slot {
    seq: AtomicU64,
    words: [AtomicU64; WORDS],
}

impl Slot {
    pub fn new() -> Slot {
        Slot { seq: AtomicU64::new(0), words: Default::default() }
    }

    /// Only one thread may write.
    pub fn write(&self, frame: &EngineFrame) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        for (a, w) in self.words.iter().zip(frame.to_words()) {
            a.store(w, Ordering::Relaxed);
        }
        self.seq.store(s + 2, Ordering::Release);
    }

    /// `None` when a write was in flight on every try; the caller keeps its last frame.
    pub fn read(&self) -> Option<EngineFrame> {
        for _ in 0..4 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 == 0 {
                return None;
            }
            if s1 & 1 == 1 {
                continue;
            }
            let mut w = [0u64; WORDS];
            for (o, a) in w.iter_mut().zip(&self.words) {
                *o = a.load(Ordering::Relaxed);
            }
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                return Some(EngineFrame::from_words(w));
            }
        }
        None
    }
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

// Safe because `Sender` and `Receiver` are the only handles, each needs `&mut` to use, and head/tail hand cells over with acquire/release.
unsafe impl<T: Send> Sync for Ring<T> {}
unsafe impl<T: Send> Send for Ring<T> {}

pub struct Sender<T>(Arc<Ring<T>>);
pub struct Receiver<T>(Arc<Ring<T>>);

/// A single-producer single-consumer ring: `push` fails when full instead of waiting, `pop` is `None` when empty.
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

const BEEPS: usize = 8;
// The playing segment and the one before it, whose tail may overlap the new segment's intro; never more.
const VOICES: usize = 2;
const FADE_FRAMES: usize = 256;
const TRACKS: usize = 64;
const BLOCK: usize = 512;

#[derive(Clone, Copy, Default)]
struct BeepVoice {
    step: f64,
    amp: f64,
    decay: f64,
    left: usize,
    i: usize,
}

#[derive(Clone, Default)]
struct MusicVoice {
    track: Option<Arc<Track>>,
    pos: usize,
    fade_left: Option<usize>,
    /// Frames of silence before it starts, when it was asked for early.
    wait: usize,
    /// Where its main loop ends and its tail begins: the moment the next segment's intro must finish.
    body_end: usize,
}

/// Where a new segment must be to line up with `old`: (frames to wait, start position), or None when there is nothing to line up with
/// or they are more than a whole loop apart.
fn seam_start(old: &MusicVoice, lead: usize, body: usize, len: usize) -> Option<(usize, usize)> {
    if old.track.is_none() || old.fade_left.is_some() {
        return None;
    }
    let to_handoff = old.body_end as i64 + old.wait as i64 - old.pos as i64;
    let start = lead as i64 - to_handoff;
    match start {
        s if s >= 0 && (s as usize) < len => Some((0, s as usize)),
        s if s < 0 && -s <= body as i64 => Some(((-s) as usize, 0)),
        _ => None,
    }
}

impl MusicVoice {
    fn fade_out(&mut self) {
        if self.track.is_some() && self.fade_left.is_none() {
            self.fade_left = Some(FADE_FRAMES);
        }
    }
}

/// Mixes the engine, beeps and music through their buses into stereo frames.
pub struct Mixer {
    rate: f64,
    synth: Option<Box<Synth>>,
    frame: EngineFrame,
    cues: [bool; 3],
    beeps: [BeepVoice; BEEPS],
    voices: [MusicVoice; VOICES],
    tracks: Vec<Option<Arc<Track>>>,
    db: [f32; 4],
    mute: [bool; 4],
    scratch: [[f32; 2]; BLOCK],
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
            synth: None,
            frame: EngineFrame { silent: true, ..Default::default() },
            cues: [false; 3],
            beeps: [BeepVoice::default(); BEEPS],
            voices: Default::default(),
            tracks: vec![None; TRACKS],
            db: [0.0; 4],
            mute: [false; 4],
            scratch: [[0.0; 2]; BLOCK],
            commands,
            slot,
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    fn apply(&mut self, c: Command) {
        match c {
            Command::Beep { hz, sec, amp, decay } => {
                let v = BeepVoice { step: std::f64::consts::TAU * hz as f64 / self.rate, amp: amp as f64, decay: decay as f64, left: (sec as f64 * self.rate) as usize, i: 0 };
                let slot = self.beeps.iter().position(|b| b.left == 0).unwrap_or(0);
                self.beeps[slot] = v;
            }
            Command::Track { id, track } => {
                if let Some(t) = self.tracks.get_mut(id as usize) {
                    *t = Some(track);
                }
            }
            Command::PlayTrack { id, from_sec, lead_in_sec, body_sec } => {
                let Some(Some(track)) = self.tracks.get(id as usize) else { return };
                let frames = |sec: f32| (sec.max(0.0) as f64 * self.rate).round() as usize;
                let (lead, body) = (frames(lead_in_sec), frames(body_sec));
                let mut old = std::mem::take(&mut self.voices[0]);
                let (wait, pos) = seam_start(&old, lead, body, track.frames.len()).unwrap_or_else(|| {
                    old.fade_out();
                    (0, frames(from_sec))
                });
                self.voices[1] = old;
                self.voices[0] = MusicVoice { track: Some(track.clone()), pos, fade_left: None, wait, body_end: lead + body };
            }
            Command::StopMusic => self.voices.iter_mut().for_each(MusicVoice::fade_out),
            Command::BusDb { bus, db } => self.db[bus_index(bus)] = db,
            Command::BusMute { bus, mute } => self.mute[bus_index(bus)] = mute,
            Command::Cue(c) => self.cues[c as usize] = true,
            Command::Engine(s) => self.synth = Some(s),
        }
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
        if let Some(f) = self.slot.read() {
            self.frame = f;
        }
        for chunk in out.chunks_mut(BLOCK) {
            self.block(chunk);
        }
    }

    fn block(&mut self, out: &mut [[f32; 2]]) {
        let n = out.len();
        out.iter_mut().for_each(|f| *f = [0.0; 2]);
        let (master, music, engine, sfx) = (self.gain(Bus::Master), self.gain(Bus::Music), self.gain(Bus::Engine), self.gain(Bus::Sfx));
        if let (Some(synth), false) = (self.synth.as_mut(), self.frame.silent) {
            let mut inp = self.frame.inputs;
            inp.bov = std::mem::take(&mut self.cues[Cue::BlowOff as usize]);
            inp.nitrous_trigger = std::mem::take(&mut self.cues[Cue::NitrousTrigger as usize]);
            inp.nitrous_empty = std::mem::take(&mut self.cues[Cue::NitrousEmpty as usize]);
            synth.fill(&mut self.scratch, n, &inp);
            let g = engine * db_to_linear(self.frame.volume_db) as f32;
            for (o, s) in out.iter_mut().zip(&self.scratch) {
                o[0] += s[0] * g;
                o[1] += s[1] * g;
            }
        }
        for b in self.beeps.iter_mut().filter(|b| b.left > 0) {
            let take = b.left.min(n);
            for o in out.iter_mut().take(take) {
                let t = b.i as f64 / self.rate;
                let s = (libm::sin(b.step * b.i as f64) * b.amp * libm::exp(-b.decay * t)) as f32 * sfx;
                o[0] += s;
                o[1] += s;
                b.i += 1;
            }
            b.left -= take;
        }
        for v in self.voices.iter_mut() {
            let Some(t) = &v.track else { continue };
            let skip = v.wait.min(n);
            v.wait -= skip;
            let room = n - skip;
            let mut take = t.frames.len().saturating_sub(v.pos).min(room);
            if let Some(f) = v.fade_left {
                take = take.min(f);
            }
            for (i, (o, s)) in out[skip..].iter_mut().zip(&t.frames[v.pos.min(t.frames.len())..]).take(take).enumerate() {
                let g = v.fade_left.map_or(music, |f| music * (f - i) as f32 / FADE_FRAMES as f32);
                o[0] += s[0] * g;
                o[1] += s[1] * g;
            }
            v.pos += take;
            v.fade_left = v.fade_left.map(|f| f - take);
            if take < room || v.fade_left == Some(0) {
                *v = MusicVoice::default();
            }
        }
        for o in out.iter_mut() {
            o[0] = (o[0] * master).clamp(-1.0, 1.0);
            o[1] = (o[1] * master).clamp(-1.0, 1.0);
        }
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

    fn peak(out: &[[f32; 2]]) -> f32 {
        out.iter().map(|f| f[0].abs()).fold(0.0, f32::max)
    }

    #[test]
    fn slot_returns_what_was_written() {
        let s = Slot::new();
        assert_eq!(s.read(), None);
        let f = EngineFrame { inputs: Inputs { rpm: 3500.5, nitrous_on: true, limiting: true, ..Default::default() }, volume_db: -12.0, silent: true };
        s.write(&f);
        assert_eq!(s.read(), Some(f));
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
        let frames: Vec<[f32; 2]> = (0..1000).map(|i| [i as f32 / 1000.0; 2]).collect();
        tx.push(Command::Track { id: 3, track: Arc::new(Track { frames }) }).ok();
        tx.push(Command::PlayTrack { id: 3, from_sec: 500.0 / 22050.0, lead_in_sec: 0.0, body_sec: 0.0 }).ok();
        let mut out = vec![[0.0; 2]; 1000];
        m.render(&mut out);
        assert!((out[0][0] - 0.5).abs() < 0.01);
        assert_eq!(out[600][0], 0.0);
    }

    const R: usize = 22050;

    /// Segments 4 s long (1 s intro, 2 s loop, 1 s tail): track 0 clicks 0.25 where its tail starts, track 1 clicks 0.5 where its loop starts.
    fn music_mixer() -> (Sender<Command>, Mixer) {
        let (mut tx, _slot, m) = mixer();
        for (id, at, v) in [(0, 3 * R, 0.25), (1, R, 0.5)] {
            let mut frames = vec![[0.0; 2]; 4 * R];
            frames[at] = [v; 2];
            tx.push(Command::Track { id, track: Arc::new(Track { frames }) }).ok();
        }
        (tx, m)
    }

    fn play(id: u16, from_sec: f32) -> Command {
        Command::PlayTrack { id, from_sec, lead_in_sec: 1.0, body_sec: 2.0 }
    }

    /// Plays track 0 for `played` frames, then asks for track 1 with a wrong estimate; returns where each click landed after the ask.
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

    #[test]
    fn a_segment_asked_for_after_the_handoff_starts_inside_its_loop_still_in_step() {
        let old = |pos| MusicVoice { track: Some(Arc::new(Track { frames: vec![] })), pos, body_end: 3 * R, ..Default::default() };
        assert_eq!(seam_start(&old(3 * R + 100), R, 2 * R, 4 * R), Some((0, R + 100)));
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
        assert!(out.iter().all(|f| f[0] <= 0.5), "never more than two segments");
    }

    #[test]
    fn stopping_music_fades_to_silence() {
        let (mut tx, _slot, mut m) = mixer();
        tx.push(Command::Track { id: 0, track: Arc::new(Track { frames: vec![[0.25; 2]; R] }) }).ok();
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
    fn engine_is_silent_until_a_synth_and_a_live_frame_arrive() {
        let (mut tx, slot, mut m) = mixer();
        let mut out = vec![[0.0; 2]; 2048];
        let frame = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db: 0.0, silent: false };
        slot.write(&frame);
        m.render(&mut out);
        assert_eq!(peak(&out), 0.0);
        tx.push(Command::Engine(Box::new(Synth::new(&SynthConfig::default(), 22050.0)))).ok();
        m.render(&mut out);
        assert!(peak(&out) > 0.0);
        slot.write(&EngineFrame { silent: true, ..frame });
        m.render(&mut out);
        assert_eq!(peak(&out), 0.0);
    }

    #[test]
    fn a_cue_fires_on_exactly_one_render() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, engine_noise_level: 0.0, ..Default::default() };
        let render = |cue: bool| {
            let (mut tx, slot, mut m) = mixer();
            tx.push(Command::Engine(Box::new(Synth::new(&cfg, 22050.0)))).ok();
            if cue {
                tx.push(Command::Cue(Cue::BlowOff)).ok();
            }
            slot.write(&EngineFrame { inputs: Inputs { rpm: 3000.0, boost: 1.0, ..Default::default() }, ..Default::default() });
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
}

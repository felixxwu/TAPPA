//! Prints what the mixer costs, in milliseconds of work per second of audio.

#![allow(clippy::disallowed_methods)]

use std::time::Instant;
use synth::layer::LayerFrame;
use synth::mix::{ring, silent_frames, silent_layers, slot, Command, EngineFrame, Mixer, ENGINES, LAYERS};
use synth::shot::{Part, Shot};
use synth::{Inputs, Synth, SynthConfig};

const RATE: f64 = 48_000.0;
const BLOCK: usize = 128;
const SECONDS: usize = 60;
const BEEPS: usize = 8;
const SHOTS: usize = 16;
const CAR_LAYERS: usize = 10;
const REMOTE_LAYERS: usize = 1;

fn cost(engines: usize, beeps: usize, shots: usize, layers: usize) -> f64 {
    let (mut tx, rx) = ring();
    let (mut writer, reader) = slot();
    let mut mixer = Mixer::new(RATE, rx, reader);
    let mut frames = silent_frames();
    for (voice, frame) in frames.iter_mut().enumerate().take(engines) {
        tx.push(Command::Engine { voice, synth: Box::new(Synth::new(&SynthConfig::default(), RATE)) }).ok();
        *frame = EngineFrame { inputs: Inputs { rpm: 3000.0 + voice as f64 * 400.0, throttle: 1.0, ..Default::default() }, volume_db: -20.0, silent: false };
    }
    let mut layer_frames = silent_layers();
    for (i, layer) in layer_frames.iter_mut().enumerate().take(layers) {
        *layer = LayerFrame { amp: 0.02, hz: 500.0 + 10.0 * i as f32, q: 1.0, grain_hz: 200.0, ..LayerFrame::read(|_| 0.0) };
    }
    writer.write(&frames, &layer_frames);
    for i in 0..beeps {
        tx.push(Command::Beep { hz: 600.0 + i as f32 * 100.0, sec: SECONDS as f32, amp: 0.05, decay: 0.0 }).ok();
    }
    let mut shot = Shot { gain: 0.05, ..Default::default() };
    shot.parts[..3].fill(Part { tone_hz: 900.0, tone_amp: 0.5, noise_hz: 2000.0, noise_q: 1.0, noise_amp: 0.5, length_s: SECONDS as f32, ..Default::default() });
    for _ in 0..shots {
        tx.push(Command::Shot(shot)).ok();
    }
    let mut block = [[0.0f32; 2]; BLOCK];
    let started = Instant::now();
    for _ in 0..SECONDS * RATE as usize / BLOCK {
        mixer.render(&mut block);
        std::hint::black_box(&block);
    }
    started.elapsed().as_secs_f64() * 1000.0 / SECONDS as f64
}

fn main() {
    let lobby = CAR_LAYERS + (ENGINES - 1) * REMOTE_LAYERS;
    for (engines, beeps, shots, layers) in [(0, 0, 0, 0), (1, 0, 0, 0), (1, BEEPS, 0, 0), (ENGINES, 0, 0, 0), (ENGINES, BEEPS, 0, 0), (0, 0, SHOTS, 0), (1, 0, 0, CAR_LAYERS), (ENGINES, 0, 0, lobby), (ENGINES, 0, SHOTS, LAYERS)] {
        println!("{engines} engines, {beeps} beeps, {shots} shots, {layers} layers: {:.2} ms per second", cost(engines, beeps, shots, layers));
    }
}

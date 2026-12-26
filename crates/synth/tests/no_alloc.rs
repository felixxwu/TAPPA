//! The audio thread must never wait on the memory allocator, so rendering is watched for every allocation and free.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use synth::layer::{LayerFrame, Peak};
use synth::mix::{ring, silent_frames, silent_layers, slot, Command, EngineFrame, Mixer};
use synth::shot::{Part, Shot};
use synth::{Inputs, Synth, SynthConfig};

struct Counting;

thread_local! {
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

fn count() {
    CALLS.with(|c| c.set(c.get() + 1));
}

// SAFETY: every call is passed on unchanged to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count();
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn rendering_shots_layers_and_engines_never_touches_the_allocator() {
    let (mut tx, rx) = ring();
    let (mut writer, reader) = slot();
    let mut mixer = Mixer::new(48_000.0, rx, reader);
    let (mut frames, mut layers) = (silent_frames(), silent_layers());
    frames[0] = EngineFrame { inputs: Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }, volume_db: 0.0, silent: false };
    layers.fill(LayerFrame { amp: 0.1, hz: 900.0, q: 1.0, grain_hz: 50.0, grain_attack_ms: 10.0, grain_release_ms: 40.0, pan: 0.3, peaks: [Peak { hz: 800.0, db: 6.0, q: 1.0 }; 2] });
    writer.write(&frames, &layers);
    writer.muffle(900.0);
    tx.push(Command::Engine { voice: 0, synth: Box::new(Synth::new(&SynthConfig::default(), 48_000.0)) }).ok();
    let mut shot = Shot { gain: 1.0, vary: 0.1, ..Default::default() };
    shot.parts.fill(Part { tone_hz: 500.0, tone_amp: 1.0, noise_hz: 2000.0, noise_q: 1.0, noise_amp: 1.0, length_s: 0.01, ..Default::default() });
    for _ in 0..40 {
        tx.push(Command::Shot(shot)).ok();
        tx.push(Command::Beep { hz: 800.0, sec: 0.01, amp: 1.0, decay: 0.0 }).ok();
    }
    let mut out = [[0.0; 2]; 1024];
    let before = CALLS.with(Cell::get);
    mixer.render(&mut out);
    let during = CALLS.with(Cell::get) - before;
    assert_eq!(during, 0);
    assert!(out.iter().any(|f| f[0] != 0.0));
}

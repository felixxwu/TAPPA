//! Prints what the mixer costs, in milliseconds of work per second of audio; `mix_cost_web.mjs` times the same cases as WASM.

#![allow(clippy::disallowed_methods)]

use std::cell::RefCell;
use std::time::Instant;
use synth::layer::{LayerFrame, Peak};
use synth::mix::{ring, silent_frames, silent_layers, slot, Command, EngineFrame, Mixer, Sender, SlotWriter, ENGINES, LAYERS, LAYERS_PER_CAR};
use synth::shot::{Part, Shot};
use synth::{Inputs, Synth, SynthConfig};

const RATE: f64 = 48_000.0;
const BLOCK: usize = 128;
const SECONDS: usize = 60;
const BEEPS: usize = 8;
const SHOTS: usize = 16;
const CAR_LAYERS: usize = LAYERS_PER_CAR;
const REMOTE_LAYERS: usize = 1;
const LOBBY: usize = CAR_LAYERS + (ENGINES - 1) * REMOTE_LAYERS;

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    engines: usize,
    beeps: usize,
    shots: usize,
    layers: usize,
    driving: bool,
    crash: bool,
    muffled: bool,
}

const fn case(name: &'static str, engines: usize, beeps: usize, shots: usize, layers: usize) -> Case {
    Case { name, engines, beeps, shots, layers, driving: false, crash: false, muffled: false }
}

const CASES: [Case; 12] = [
    case("nothing", 0, 0, 0, 0),
    case("1 engine", 1, 0, 0, 0),
    case("1 engine, 8 beeps", 1, BEEPS, 0, 0),
    case("8 engines", ENGINES, 0, 0, 0),
    case("8 engines, 8 beeps", ENGINES, BEEPS, 0, 0),
    case("16 three-part shots", 0, 0, SHOTS, 0),
    case("1 engine, 12 layers", 1, 0, 0, CAR_LAYERS),
    case("8 engines, 19 layers", ENGINES, 0, 0, LOBBY),
    case("8 engines, 16 shots, 96 layers", ENGINES, 0, SHOTS, LAYERS),
    Case { driving: true, ..case("driving: 1 engine, rolling, two skids, wind", 1, 0, 0, 0) },
    Case { driving: true, crash: true, ..case("driving through a big crash: and a scrape, three 3-part noises", 1, 0, 0, 0) },
    Case { driving: true, muffled: true, ..case("driving, from the cockpit", 1, 0, 0, 0) },
];

fn driving() -> [(usize, LayerFrame); 5] {
    let layer = |amp, hz, q, grain_hz, pan| LayerFrame { amp, hz, q, grain_hz, pan, ..LayerFrame::read(|_| 0.0) };
    [
        (0, layer(0.4, 700.0, 0.4, 4000.0, -0.6)),
        (1, layer(0.4, 700.0, 0.4, 4000.0, 0.6)),
        (4, layer(2.5, 950.0, 6.0, 8000.0, -0.6)),
        (5, layer(2.5, 950.0, 6.0, 8000.0, 0.6)),
        (6, layer(0.31, 600.0, 0.35, 0.0, 0.0)),
    ]
}

fn scraping() -> LayerFrame {
    let peak = |hz, db| Peak { hz, db, q: 0.75 };
    LayerFrame { amp: 0.3, hz: 700.0, q: 0.6, grain_hz: 350.0, grain_attack_ms: 15.0, grain_release_ms: 60.0, peaks: [peak(420.0, 5.0), peak(1500.0, 4.0)], ..LayerFrame::read(|_| 0.0) }
}

fn crash_part() -> Part {
    Part { slide_s: 1.0, noise_hz: 600.0, noise_end_hz: 300.0, noise_q: 0.8, noise_amp: 0.2, length_s: SECONDS as f32, ..Default::default() }
}

fn setup(case: Case) -> (Mixer, Sender<Command>, SlotWriter) {
    let Case { engines, beeps, shots, layers, .. } = case;
    let (mut tx, rx) = ring();
    let (mut writer, reader) = slot();
    let mixer = Mixer::new(RATE, rx, reader);
    let mut frames = silent_frames();
    for (voice, frame) in frames.iter_mut().enumerate().take(engines) {
        tx.push(Command::Engine { voice, synth: Box::new(Synth::new(&SynthConfig::default(), RATE)) }).ok();
        *frame = EngineFrame { inputs: Inputs { rpm: 3000.0 + voice as f64 * 400.0, throttle: 1.0, ..Default::default() }, volume_db: -20.0, silent: false };
    }
    let mut layer_frames = silent_layers();
    for (i, layer) in layer_frames.iter_mut().enumerate().take(layers) {
        *layer = LayerFrame { amp: 0.02, hz: 500.0 + 10.0 * i as f32, q: 1.0, grain_hz: 200.0, ..LayerFrame::read(|_| 0.0) };
    }
    if case.driving {
        for (i, layer) in driving() {
            layer_frames[i] = layer;
        }
    }
    if case.crash {
        layer_frames[7] = scraping();
        let mut noise = Shot { gain: 0.3, ..Default::default() };
        noise.parts[..3].fill(crash_part());
        for _ in 0..3 {
            tx.push(Command::Shot(noise)).ok();
        }
    }
    writer.write(&frames, &layer_frames);
    writer.muffle(if case.muffled { 1800.0 } else { 0.0 });
    for i in 0..beeps {
        tx.push(Command::Beep { hz: 600.0 + i as f32 * 100.0, sec: SECONDS as f32, amp: 0.05, decay: 0.0 }).ok();
    }
    let mut shot = Shot { gain: 0.05, ..Default::default() };
    shot.parts[..3].fill(Part { tone_hz: 900.0, tone_amp: 0.5, noise_hz: 2000.0, noise_q: 1.0, noise_amp: 0.5, length_s: SECONDS as f32, ..Default::default() });
    for _ in 0..shots {
        tx.push(Command::Shot(shot)).ok();
    }
    (mixer, tx, writer)
}

fn run(mixer: &mut Mixer) {
    let mut block = [[0.0f32; 2]; BLOCK];
    for _ in 0..SECONDS * RATE as usize / BLOCK {
        mixer.render(&mut block);
        std::hint::black_box(&block);
    }
}

thread_local! {
    static HELD: RefCell<Option<(Mixer, Sender<Command>, SlotWriter)>> = const { RefCell::new(None) };
}

#[no_mangle]
pub extern "C" fn web_setup(index: usize) -> bool {
    let next = CASES.get(index).map(|&case| setup(case));
    HELD.with_borrow_mut(|held| *held = next);
    index < CASES.len()
}

#[no_mangle]
pub extern "C" fn web_run() {
    HELD.with_borrow_mut(|held| {
        if let Some((mixer, ..)) = held {
            run(mixer);
        }
    });
}

fn main() {
    for case in CASES {
        let (mut mixer, _tx, _writer) = setup(case);
        let started = Instant::now();
        run(&mut mixer);
        println!("{}: {:.2} ms per second", case.name, started.elapsed().as_secs_f64() * 1000.0 / SECONDS as f64);
    }
}

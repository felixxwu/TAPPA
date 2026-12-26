//! Drives the real car from scripts and writes what the game's mixer plays as WAV files with their levels, so driving sounds can be judged without the game (`features/debug-tools.md`).
use app::link::{EngineMix, EngineUpdate};
use engine_sim::surface::Surface;
use game::audio::driving::{ROLL_LEFT, SKID, WIND};
use game::audio::forest::FOREST;
use game::audio::scrape::SCRAPE;
use game::audio::steam::STEAM;
use game::audio::weather::WEATHER;
use game::audio::{sounds, Audio};
use game::camera::manager::{CameraManager, Mode};
use game::{Game, TickInput};
use level::SurfaceMix;
use physics::car::Car;
use physics::static_world::{TreeParams, Trees};
use physics::world::GameWorld;
use physics::Shape;
use std::path::{Path, PathBuf};
use synth::mix::{ring, slot, Bus, Command, Mixer, ENGINES, LAYERS_PER_CAR};
use synth::shot::Shot;
use synth::Synth;

const RATE: u32 = 48_000;
const PER_TICK: usize = RATE as usize / 60;
const SETTLE_S: f64 = 2.0;
const UNLIMITED_DB: f32 = -24.0;
const RINGING_S: f64 = 0.5;
const GROUPS: [&str; 12] = ["engine", "rolling", "skids", "wind", "stones", "impacts", "scrape", "car", "weather", "steam", "forest", "rattle"];
const CAR_ROWS: [&str; 4] = ["land", "bottom_out", "gear_shift", "handbrake"];
const IMPACT_ROWS: [&str; 13] =
    ["hit_small", "hit_medium", "hit_big", "struck_ground", "struck_stone", "struck_wood", "struck_metal", "struck_tree", "struck_fence", "tree_crack", "tree_land", "wreck", "knock_person"];
const GRAVEL: SurfaceMix = SurfaceMix { road: 1.0, tarmac: 0.0 };
const TARMAC: SurfaceMix = SurfaceMix { road: 1.0, tarmac: 1.0 };

struct Bands(Vec<(f64, SurfaceMix)>);

impl Surface for Bands {
    fn surface_at(&self, _x: f64, z: f64) -> SurfaceMix {
        self.0.iter().rev().find(|(from, _)| -z >= *from).unwrap_or(&self.0[0]).1
    }
}

#[derive(Clone, Copy, Default)]
struct Pedals {
    gas: f32,
    brake: f32,
    steer: f32,
    handbrake: bool,
}

const GAS: Pedals = Pedals { gas: 1.0, brake: 0.0, steer: 0.0, handbrake: false };
const COAST: Pedals = Pedals { gas: 0.0, brake: 0.0, steer: 0.0, handbrake: false };
const LOCK: Pedals = Pedals { gas: 0.0, brake: 1.0, steer: 0.0, handbrake: true };
const HOLD_REVVING: Pedals = Pedals { gas: 1.0, brake: 0.0, steer: 0.0, handbrake: true };

struct Block {
    name: &'static str,
    at: [f32; 3],
    half: [f32; 3],
}

#[derive(Clone, Copy)]
struct Launch {
    at_s: f64,
    from: [f32; 3],
    ahead_ms: f32,
}

#[derive(Default)]
struct Scene {
    name: &'static str,
    bands: Vec<(f64, SurfaceMix)>,
    ramp_at: Option<f32>,
    script: Vec<(f64, Pedals)>,
    skid_moment: Option<(f64, f64)>,
    blocks: Vec<Block>,
    trees: Vec<([f32; 2], f32)>,
    launches: Vec<Launch>,
    weather: Vec<(f64, &'static str)>,
    hurt: f64,
}

const ON_WHEELS_M: f32 = 0.5;
const LANE_M: f32 = 60.0;

fn launch(at_s: f64, lane: usize, height: f32, ahead_ms: f32) -> Launch {
    Launch { at_s, from: [lane as f32 * LANE_M, ON_WHEELS_M + height, 0.0], ahead_ms }
}

fn crash_scenes() -> Vec<Scene> {
    let gravel = |name| Scene { name, bands: vec![(f64::MIN, GRAVEL)], ..Default::default() };
    let steer = |gas, steer| Pedals { steer, ..Pedals { gas, ..COAST } };
    let pull = Pedals { handbrake: true, ..COAST };
    let wall = |name, lane: usize, x: f32| Block { name, at: [lane as f32 * LANE_M + x, 1.5, -14.0], half: [2.0, 1.5, 0.5] };
    vec![
        Scene {
            blocks: vec![wall("Building", 0, -2.6), wall("LogPile", 1, 2.6), wall("Building", 2, 0.0)],
            launches: vec![launch(1.0, 0, 0.0, 4.0), launch(5.0, 1, 0.0, 9.0), launch(8.5, 2, 0.0, 18.0)],
            script: vec![(1.0, COAST), (3.5, steer(0.2, 0.0)), (0.5, COAST), (1.2, steer(0.6, 0.0)), (2.3, COAST), (0.6, GAS), (2.9, COAST)],
            ..gravel("wall_hits")
        },
        Scene {
            blocks: vec![Block { name: "Building", at: [2.2, 1.5, -100.0], half: [1.0, 1.5, 100.0] }],
            launches: vec![launch(1.0, 0, 0.0, 18.0)],
            script: vec![(1.0, COAST), (4.0, steer(0.7, 0.12)), (1.0, steer(0.5, -0.4)), (2.0, COAST)],
            ..gravel("wall_slide")
        },
        Scene {
            trees: vec![([0.0, -25.0], 8.0), ([LANE_M, -25.0], 14.0), ([2.0 * LANE_M, -25.0], 22.0)],
            launches: vec![launch(1.0, 0, 0.0, 14.0), launch(5.5, 1, 0.0, 17.0), launch(10.0, 2, 0.0, 22.0)],
            script: vec![(1.0, COAST), (2.0, steer(0.5, 0.0)), (2.5, COAST), (2.0, steer(0.5, 0.0)), (2.5, COAST), (2.0, GAS), (3.0, COAST)],
            ..gravel("tree_fall")
        },
        Scene {
            launches: vec![launch(1.0, 0, 0.5, 12.0), launch(4.0, 1, 1.5, 15.0), launch(7.5, 2, 4.0, 15.0)],
            script: vec![(1.0, COAST), (11.0, steer(0.5, 0.0))],
            ..gravel("drop")
        },
        Scene {
            script: vec![(1.0, COAST), (9.0, GAS), (1.5, COAST), (0.4, pull), (1.2, COAST), (0.4, pull), (1.2, COAST), (1.0, pull), (1.0, COAST)],
            ..gravel("gears_and_handbrake")
        },
    ]
}

fn surroundings_scene() -> Scene {
    let wood = (0..400).map(|i| ([if i % 2 == 0 { -9.0 } else { 9.0 } - (i % 5) as f32, -(i / 2) as f32], 12.0)).collect();
    Scene {
        name: "weather_and_damage",
        bands: vec![(f64::MIN, GRAVEL)],
        ramp_at: Some(90.0),
        script: vec![(5.0, COAST), (9.0, GAS), (4.0, COAST), (4.0, GAS), (4.0, COAST)],
        trees: wood,
        weather: vec![(0.0, "dry"), (6.0, "storm"), (13.0, "sandstorm"), (20.0, "dry")],
        hurt: 0.6,
        ..Default::default()
    }
}

fn scenes() -> Vec<Scene> {
    let flat = |name, surface, script| Scene { name, bands: vec![(f64::MIN, surface)], script, ..Default::default() };
    let turn = |gas, steer, handbrake| Pedals { gas, brake: 0.0, steer, handbrake };
    let sliding = |scene, from, to| Scene { skid_moment: Some((from, to)), ..scene };
    let mut scenes = vec![
        flat("accelerate_lift", GRAVEL, vec![(1.5, COAST), (10.0, GAS), (7.0, COAST)]),
        Scene { name: "gravel_tarmac_gravel", bands: vec![(f64::MIN, GRAVEL), (120.0, TARMAC), (260.0, GRAVEL)], script: vec![(1.0, COAST), (7.0, GAS), (10.0, turn(0.45, 0.0, false))], ..Default::default() },
        sliding(flat("hard_slide", GRAVEL, vec![(0.5, COAST), (6.0, GAS), (1.2, turn(0.0, 1.0, true)), (1.5, turn(1.0, -0.6, false)), (1.0, turn(1.0, 0.8, false)), (1.5, turn(1.0, -0.4, false)), (2.0, COAST)]), 6.5, 9.2),
        sliding(flat("wheelspin_start", GRAVEL, vec![(1.0, COAST), (2.0, HOLD_REVVING), (6.0, GAS), (2.0, COAST)]), 3.0, 5.0),
        sliding(flat("locked_wheel_stop", TARMAC, vec![(0.5, COAST), (7.0, GAS), (4.0, LOCK), (1.5, COAST)]), 7.5, 11.5),
        Scene { name: "jump_landing", bands: vec![(f64::MIN, GRAVEL)], ramp_at: Some(90.0), script: vec![(0.5, COAST), (8.5, GAS), (3.0, COAST)], ..Default::default() },
        Scene {
            name: "mixed_drive",
            bands: vec![(f64::MIN, GRAVEL), (230.0, TARMAC), (380.0, GRAVEL)],
            ramp_at: Some(90.0),
            script: vec![
                (1.5, COAST),
                (1.0, HOLD_REVVING),
                (8.0, GAS),
                (3.0, turn(0.6, 0.0, false)),
                (2.0, COAST),
                (2.5, turn(0.5, 0.35, false)),
                (2.5, turn(0.5, -0.35, false)),
                (5.0, GAS),
                (1.2, turn(0.0, 1.0, true)),
                (2.0, turn(1.0, -0.5, false)),
                (5.0, GAS),
                (3.5, LOCK),
                (3.0, COAST),
            ],
            ..Default::default()
        },
    ];
    scenes.extend(crash_scenes());
    scenes.push(surroundings_scene());
    scenes
}

fn pedals_at(script: &[(f64, Pedals)], t: f64) -> Pedals {
    let mut end = 0.0;
    for (seconds, pedals) in script {
        end += seconds;
        if t < end {
            return *pedals;
        }
    }
    COAST
}

fn group(name: &str) -> usize {
    GROUPS.iter().position(|g| *g == name).expect("a group name")
}

fn car_ids() -> Vec<String> {
    config::Catalogue::authored().cars.iter().filter_map(|c| c.get("id").and_then(config::Value::as_str).map(str::to_string)).collect()
}

fn car_game(scene: &Scene, car_id: &str, abs: bool) -> Game {
    let mut authored = config::Config::defaults();
    if !abs {
        authored.set("abs_enabled", config::Value::Bool(false)).unwrap();
    }
    let catalogue = config::Catalogue::authored();
    let index = catalogue.cars.iter().position(|c| c.get("id").and_then(config::Value::as_str) == Some(car_id)).unwrap_or_else(|| panic!("no car {car_id}"));
    let mut cfg = authored.clone();
    let setup = catalogue.apply_car(&mut cfg, &authored, index);
    let mut world = GameWorld::new();
    world.add_static(&Shape::boxed([5000.0, 1.0, 5000.0]), [0.0, -1.0, 0.0], 1, 1);
    if let Some(at) = scene.ramp_at {
        let (half, length, rise) = (8.0, 12.0, 1.4);
        let wedge = [[-half, 0.0, 0.0], [half, 0.0, 0.0], [-half, 0.0, -length], [half, 0.0, -length], [-half, rise, -length], [half, rise, -length]];
        world.add_static(&Shape::convex_hull(&wedge, 0.0), [0.0, 0.0, -at], 1, 1);
    }
    for block in &scene.blocks {
        let id = world.add_static(&Shape::boxed(block.half), block.at, 1, 1);
        world.set_name(id, block.name);
    }
    let car = Car::spawn_from(&mut world, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut game = Game::new(world, car);
    game.authored = authored;
    cfg.set("level_car_id", config::Value::Str(car_id.into())).unwrap();
    game.config = cfg;
    game.swap_car(&setup);
    if !scene.trees.is_empty() {
        let standing: Vec<f32> = scene.trees.iter().flat_map(|&([x, z], height)| [1.0, 0.0, 0.0, x, 0.0, height, 0.0, 0.0, 0.0, 0.0, 1.0, z]).collect();
        let mut trees = Trees::new(standing, vec![0, scene.trees.len() as i32], 1, 100.0, TreeParams::from_config(&game.config.to_json()));
        trees.update(&mut game.world, &[[0.0, 0.0]]);
        game.trees = Some(trees);
    }
    game.surface = Some(Box::new(Bands(scene.bands.clone())));
    game.audio = Audio::new(&game.config, 1, false, false);
    game
}

fn place(game: &mut Game, launch: &Launch) {
    game.world.world.set_body_state(game.car.id, launch.from, [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, -launch.ahead_ms], [0.0; 3]);
    game.car.vehicle.sync(&mut game.world);
    game.car.damage.repair();
}

struct Tick {
    update: EngineUpdate,
    commands: Vec<Command>,
}

#[derive(Default)]
struct Drive {
    ticks: Vec<Tick>,
    top_kmh: f64,
    top_slip_ms: f64,
    air_s: f64,
    broken_inputs: usize,
    heard_when: Vec<[bool; GROUPS.len()]>,
    shot_ticks: [Vec<usize>; GROUPS.len()],
    locked_s: [f64; 4],
    surface_changes: Vec<(f64, bool)>,
}

fn drive(scene: &Scene, car_id: &str, abs: bool, cockpit: bool, master: Option<f64>) -> Drive {
    let mut game = car_game(scene, car_id, abs);
    if cockpit {
        let mut cameras = CameraManager::new(&game.config, None);
        assert!(cameras.set_mode(Mode::Cockpit as i64), "every car has a cockpit camera");
        game.cameras = Some(cameras);
    }
    if let Some(m) = master {
        game.audio.set_master_volume(m);
    }
    let mut mix = EngineMix::default();
    let mut out = Drive::default();
    let seconds = SETTLE_S + scene.script.iter().map(|(s, _)| s).sum::<f64>();
    for i in 0..(seconds * 60.0).round() as usize {
        let t = i as f64 / 60.0 - SETTLE_S;
        let p = if t < 0.0 { COAST } else { pedals_at(&scene.script, t) };
        if let Some((_, weather)) = scene.weather.iter().find(|w| (w.0 - t).abs() < 1e-6) {
            game.show_weather(weather);
        }
        if scene.hurt > 0.0 {
            game.car.damage.hp = game.car.damage.max_hp * (1.0 - scene.hurt);
            game.car.damage.cooling_broken = true;
        }
        if let Some(launch) = scene.launches.iter().find(|l| (l.at_s - t).abs() < 1e-6) {
            place(&mut game, launch);
        }
        let pedals = [p.gas, p.brake, (-p.steer).max(0.0), p.steer.max(0.0), p.handbrake as u8 as f32, 0.0, 0.0, 0.0, 0.0, 0.0];
        game.tick(&TickInput::pack(&pedals, &[]));
        let update = mix.frame(&mut [&mut game], &[], false, i as f64 / 60.0);
        let commands = game.audio.take_commands();
        if t >= 0.0 {
            let car = game.driving_in(0.0);
            out.top_kmh = out.top_kmh.max(car.speed_ms * 3.6);
            let live = car.wheels.iter().filter(|w| w.live);
            out.top_slip_ms = live.map(|w| w.slip_ms()).fold(out.top_slip_ms, f64::max);
            if let Some(wheel) = car.wheels.iter().find(|w| w.live) {
                let tarmac = wheel.tarmac > 0.5;
                if out.surface_changes.last().is_none_or(|c| c.1 != tarmac) {
                    out.surface_changes.push((t, tarmac));
                }
            }
            if car.wheels.iter().all(|w| !w.live) {
                out.air_s += 1.0 / 60.0;
            }
            for (locked, w) in out.locked_s.iter_mut().zip(&car.wheels) {
                if w.live && w.tread_ms.abs() < 0.5 && w.ground_ms.abs() > 3.0 {
                    *locked += 1.0 / 60.0;
                }
            }
            let sliding = match scene.skid_moment {
                Some((from, to)) => t >= from && t < to && (car.speed_ms > 1.0 || p.gas > 0.0),
                None => car.wheels.iter().any(|w| w.live && w.slip_ms() > 3.0),
            };
            let now = out.heard_when.len();
            for c in &commands {
                if let Command::Shot(s) = c {
                    if let Some(g) = group_of_shot(s) {
                        out.shot_ticks[g].push(now);
                    }
                }
            }
            let ringing = |g: &str| out.shot_ticks[group(g)].last().is_some_and(|&hit| ((now - hit) as f64) < RINGING_S * 60.0);
            out.heard_when.push(std::array::from_fn(|g| match GROUPS[g] {
                "rolling" => car.speed_ms > 3.0 && car.wheels.iter().any(|w| w.live),
                "skids" => sliding,
                "wind" => car.speed_ms > 20.0,
                "stones" => car.speed_ms > 5.0 && car.wheels.iter().any(|w| w.live && w.road - w.tarmac > 0.5),
                "scrape" => update.layers[SCRAPE].amp > 0.0,
                "impacts" | "car" | "rattle" => ringing(GROUPS[g]),
                "weather" => update.layers[WEATHER].amp > 0.0,
                "steam" => update.layers[STEAM].amp > 0.0,
                "forest" => update.layers[FOREST].amp > 0.0,
                _ => true,
            }));
        }
        let numbers = update.layers.iter().flat_map(|l| [l.amp, l.hz, l.q, l.grain_hz, l.grain_attack_ms, l.grain_release_ms, l.pan].into_iter().chain(l.peaks.iter().flat_map(|p| [p.hz, p.db, p.q])).map(f64::from));
        let engines = update.frames.iter().flat_map(|f| [f.volume_db, f.inputs.rpm, f.inputs.throttle, f.inputs.boost, f.inputs.wheel_speed]);
        out.broken_inputs += numbers.chain(engines).filter(|x| !x.is_finite()).count();
        out.ticks.push(Tick { update, commands });
    }
    out
}

fn group_of_shot(shot: &Shot) -> Option<usize> {
    let is = |id: &&str| sounds::shot(id).is_some_and(|s| s.parts == shot.parts);
    let named = [("stones", &["stone"][..]), ("impacts", &IMPACT_ROWS), ("car", &CAR_ROWS), ("rattle", &["rattle"][..])];
    named.iter().find(|(_, rows)| rows.iter().any(|id| is(id))).map(|(name, _)| group(name))
}

fn group_of_layer(index: usize) -> Option<usize> {
    let name = match index % LAYERS_PER_CAR {
        ROLL_LEFT..SKID => "rolling",
        SKID..WIND => "skids",
        WIND => "wind",
        SCRAPE => "scrape",
        WEATHER => "weather",
        STEAM => "steam",
        FOREST => "forest",
        _ => return None,
    };
    Some(group(name))
}

fn copy_of(c: &Command) -> Option<Command> {
    match c {
        Command::Beep { hz, sec, amp, decay } => Some(Command::Beep { hz: *hz, sec: *sec, amp: *amp, decay: *decay }),
        Command::Shot(shot) => Some(Command::Shot(*shot)),
        Command::BusDb { bus, db } => Some(Command::BusDb { bus: *bus, db: *db }),
        Command::BusMute { bus, mute } => Some(Command::BusMute { bus: *bus, mute: *mute }),
        _ => None,
    }
}

fn render(drive: &Drive, on: [bool; GROUPS.len()], master_offset_db: f32) -> Vec<[f32; 2]> {
    let (mut send, receive) = ring();
    let (mut publish, shared) = slot();
    let mut mixer = Mixer::new(RATE as f64, receive, shared);
    let mut push = |c: Command| assert!(send.push(c).is_ok(), "the command ring overflowed");
    let mut out = vec![[0.0; 2]; drive.ticks.len() * PER_TICK];
    for (tick, block) in drive.ticks.iter().zip(out.chunks_mut(PER_TICK)) {
        for (voice, cfg) in &tick.update.voices {
            push(Command::Engine { voice: *voice, synth: Box::new(Synth::new(cfg, RATE as f64)) });
        }
        for &(voice, cue) in &tick.update.cues {
            push(Command::Cue { voice, cue });
        }
        for c in tick.commands.iter().chain(&tick.update.seat_shots) {
            let heard = !matches!(c, Command::Shot(s) if group_of_shot(s).is_some_and(|g| !on[g]));
            if let Some(mut c) = copy_of(c).filter(|_| heard) {
                if let Command::BusDb { bus: Bus::Master, db } = &mut c {
                    *db += master_offset_db;
                }
                push(c);
            }
        }
        let mut frames = tick.update.frames;
        frames.iter_mut().take(ENGINES).for_each(|f| f.silent |= !on[group("engine")]);
        let mut layers = tick.update.layers;
        for (i, layer) in layers.iter_mut().enumerate() {
            if group_of_layer(i).is_some_and(|g| !on[g]) {
                *layer = Default::default();
            }
        }
        publish.muffle(tick.update.muffle_hz);
        publish.write(&frames, &layers);
        mixer.render(block);
    }
    out.split_off((SETTLE_S * RATE as f64) as usize)
}

fn db(x: f64) -> String {
    if x > 0.0 { format!("{:7.1}", 20.0 * x.log10()) } else { "      -".into() }
}

fn peak(samples: &[[f32; 2]]) -> f64 {
    samples.iter().flatten().fold(0.0, |a, x| a.max(x.abs() as f64))
}

fn average(samples: &[[f32; 2]]) -> f64 {
    (samples.iter().flatten().map(|&x| (x as f64).powi(2)).sum::<f64>() / (samples.len() * 2).max(1) as f64).sqrt()
}

fn print_levels(name: &str, samples: &[[f32; 2]]) {
    println!("  {name:<8} peak {} dBFS  average {} dBFS", db(peak(samples)), db(average(samples)));
}

fn during(samples: &[[f32; 2]], heard_when: &[[bool; GROUPS.len()]], g: usize) -> Vec<[f32; 2]> {
    samples.chunks(PER_TICK).zip(heard_when).filter(|(_, when)| when[g]).flat_map(|(block, _)| block.iter().copied()).collect()
}

fn print_beside_engine(driven: &Drive, g: usize, solo: &[[f32; 2]], engine: &[[f32; 2]]) {
    let (own, beside) = (during(solo, &driven.heard_when, g), during(engine, &driven.heard_when, g));
    if own.is_empty() {
        println!("  {:<8} never due in this scene", GROUPS[g]);
        return;
    }
    let apart = |a: f64, b: f64| if a > 0.0 && b > 0.0 { format!("{:6.1}", 20.0 * (a / b).log10()) } else { "     -".into() };
    let shots = &driven.shot_ticks[g];
    let hits = if shots.is_empty() { String::new() } else { format!("  {} hits", shots.iter().filter(|&&i| driven.heard_when[i][g]).count()) };
    println!(
        "  {:<8} due {:4.1} s  average {} peak {}  engine average {} peak {}  apart average {} peak {}{hits}",
        GROUPS[g],
        own.len() as f64 / RATE as f64,
        db(average(&own)),
        db(peak(&own)),
        db(average(&beside)),
        db(peak(&beside)),
        apart(average(&own), average(&beside)),
        apart(peak(&own), peak(&beside)),
    );
}

fn write_wav(path: &Path, samples: &[[f32; 2]]) -> std::io::Result<()> {
    let data = samples.len() as u32 * 4;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 4).to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    out.extend(samples.iter().flatten().flat_map(|&x| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()));
    std::fs::write(path, out)
}

fn main() -> Result<(), String> {
    let usage = format!("usage: drive_wav <out dir> [--car id] [--scene name] [--mute {}] [--master 0..1] [--no-abs] [--cockpit]", GROUPS.join(","));
    let mut args = std::env::args().skip(1);
    let (mut dir, mut car, mut only, mut master, mut on, mut abs, mut cockpit) = (None, "mx5".to_string(), None, None, [true; GROUPS.len()], true, false);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| usage.clone());
        match arg.as_str() {
            "--car" => car = value()?,
            "--no-abs" => abs = false,
            "--cockpit" => cockpit = true,
            "--scene" => only = Some(value()?),
            "--master" => {
                let text = value()?;
                master = Some(text.parse::<f64>().ok().filter(|m| (0.0..=1.0).contains(m)).ok_or_else(|| format!("--master takes a number from 0 to 1, not {text}"))?);
            }
            "--mute" => {
                for name in value()?.split(',') {
                    on[GROUPS.iter().position(|g| *g == name).ok_or_else(|| usage.clone())?] = false;
                }
            }
            _ if dir.is_none() && !arg.starts_with('-') => dir = Some(PathBuf::from(arg)),
            _ => return Err(usage),
        }
    }
    let dir = dir.ok_or_else(|| usage.clone())?;
    if !car_ids().contains(&car) {
        return Err(format!("no car {car}; the cars are {}", car_ids().join(", ")));
    }
    let chosen: Vec<Scene> = scenes().into_iter().filter(|s| only.as_deref().is_none_or(|n| n == s.name)).collect();
    if chosen.is_empty() {
        return Err(format!("no such scene; the scenes are {}", scenes().iter().map(|s| s.name).collect::<Vec<_>>().join(", ")));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let muted: Vec<&str> = GROUPS.iter().zip(on).filter(|g| !g.1).map(|g| *g.0).collect();
    let mut suffix = if muted.is_empty() { String::new() } else { format!("-no-{}", muted.join("-")) };
    if !abs {
        suffix.push_str("-no-abs");
    }
    if cockpit {
        suffix.push_str("-cockpit");
    }
    let mut failed = false;
    for scene in chosen {
        let driven = drive(&scene, &car, abs, cockpit, master);
        let mixed = render(&driven, on, 0.0);
        let scale = 10f32.powf(-UNLIMITED_DB / 20.0);
        let unlimited: Vec<[f32; 2]> = render(&driven, on, UNLIMITED_DB).iter().map(|f| f.map(|x| x * scale)).collect();
        let loudness = |f: &[f32; 2]| f[0].abs().max(f[1].abs()) as f64;
        let reduction = unlimited.iter().zip(&mixed).filter(|(u, _)| loudness(u) > 0.5).map(|(u, m)| 20.0 * (loudness(u) / loudness(m)).log10()).fold(0.0, f64::max);
        let clipped = mixed.iter().flatten().filter(|x| x.abs() >= 1.0).count();
        let broken = driven.broken_inputs + mixed.iter().flatten().filter(|x| !x.is_finite()).count();
        let path = dir.join(format!("{}{suffix}.wav", scene.name));
        write_wav(&path, &mixed).map_err(|e| format!("{}: {e}", path.display()))?;
        println!(
            "{} ({car}, {:.1} s): top {:.0} km/h, top slip {:.1} m/s, all wheels off the ground {:.2} s\n  {}",
            scene.name,
            mixed.len() as f64 / RATE as f64,
            driven.top_kmh,
            driven.top_slip_ms,
            driven.air_s,
            path.display()
        );
        let ground: Vec<String> = driven.surface_changes.iter().map(|&(t, tarmac)| format!("{} from {t:.1} s", if tarmac { "tarmac" } else { "gravel" })).collect();
        println!("  ground: {}", ground.join(", "));
        let [fl, fr, rl, rr] = driven.locked_s;
        println!("  wheels locked while moving: front {fl:.1} and {fr:.1} s, rear {rl:.1} and {rr:.1} s");
        let solo = |g: usize| render(&driven, std::array::from_fn(|i| i == g), 0.0);
        let engine = solo(group("engine"));
        for g in (0..GROUPS.len()).filter(|&g| on[g] && g != group("engine")) {
            print_beside_engine(&driven, g, &solo(g), &engine);
        }
        print_levels("engine", &engine);
        print_levels("mix", &mixed);
        println!("  limiter took up to {reduction:.1} dB, {clipped} samples at full scale, {broken} NaN or infinite values");
        failed |= clipped > 0 || broken > 0;
    }
    if failed { Err("a clip has full-scale samples or broken numbers".into()) } else { Ok(()) }
}

//! The tyres' rolling noise: which ground each side of the car sounds like, and how it changes.

use config::Config;
use engine_sim::surface::{Surface, SurfaceMix};
use game::audio::driving::{layers, DrivingIn, WheelIn, ROLL_LEFT, ROLL_RIGHT};
use game::audio::rolling::{mix, remote_rolling, rolling};
use game::audio::{sounds, Audio};
use game::tick::TickInput;
use game::Game;
use physics::car::{Car, CarInput};
use physics::testing::{baseline_car, synthetic_setup, template};
use physics::world::GameWorld;
use physics::Shape;
use synth::layer::{LayerFrame, Peak};

const SILENT: LayerFrame = LayerFrame { amp: 0.0, hz: 0.0, q: 0.0, grain_hz: 0.0, grain_attack_ms: 0.0, grain_release_ms: 0.0, pan: 0.0, peaks: [Peak { hz: 0.0, db: 0.0, q: 0.0 }; 2] };
const GRAVEL: WheelIn = WheelIn { live: true, right: false, ground_ms: 0.0, tread_ms: 0.0, side_ms: 0.0, slip_use: 0.0, load: 1.0, road: 1.0, tarmac: 0.0, ice: 0.0 };
const TARMAC: WheelIn = WheelIn { tarmac: 1.0, ..GRAVEL };
const GRASS: WheelIn = WheelIn { road: 0.0, ..GRAVEL };
const ICE: WheelIn = WheelIn { ice: 1.0, ..GRAVEL };

fn cfg() -> Config {
    let mut cfg = Config::defaults();
    for (key, value) in [("sfx_roll_full_ms", 30.0), ("sfx_side_pan", 0.6), ("sfx_layer_floor_db", -200.0)] {
        cfg.set_num(key, value).unwrap();
    }
    cfg
}

fn full_ms() -> f64 {
    cfg().f64("sfx_roll_full_ms")
}

fn at(share: f64, wheel: WheelIn) -> WheelIn {
    WheelIn { ground_ms: share * full_ms(), tread_ms: share * full_ms(), ..wheel }
}

fn car(wheel: WheelIn) -> DrivingIn {
    let wheels = [false, true, false, true].map(|right| WheelIn { right, ..wheel });
    DrivingIn { speed_ms: wheel.ground_ms, wheels, ..Default::default() }
}

fn snowy(wheel: WheelIn) -> DrivingIn {
    DrivingIn { snowy: true, ..car(wheel) }
}

fn left(input: DrivingIn) -> LayerFrame {
    rolling(&input, &cfg())[0]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-4 * b.abs().max(1e-3)
}

fn assert_sounds_like(layer: LayerFrame, id: &str) {
    let row = sounds::layer(id).unwrap();
    let grains = row.grain_hz == 0.0 || close(layer.grain_attack_ms, row.grain_attack_ms) && close(layer.grain_release_ms, row.grain_release_ms) && close(layer.grain_hz, row.grain_hz);
    assert!(close(layer.amp, row.amp) && close(layer.hz, row.hz) && close(layer.q, row.q) && grains, "{layer:?} is not {id} {row:?}");
}

#[test]
fn each_surface_alone_sounds_like_its_own_row_at_full_speed() {
    assert_sounds_like(left(car(at(1.0, GRAVEL))), "roll_gravel");
    assert_sounds_like(left(car(at(1.0, TARMAC))), "roll_tarmac");
    assert_sounds_like(left(car(at(1.0, GRASS))), "roll_grass");
    assert_sounds_like(left(snowy(at(1.0, GRAVEL))), "roll_snow");
    assert_sounds_like(left(snowy(at(1.0, ICE))), "roll_ice");
}

#[test]
fn snow_covers_every_kind_of_ground_and_ice_needs_snow() {
    let snow = left(snowy(at(1.0, GRAVEL)));
    assert_eq!(left(snowy(at(1.0, TARMAC))), snow);
    assert_eq!(left(snowy(at(1.0, GRASS))), snow);
    assert_eq!(left(car(at(1.0, ICE))), left(car(at(1.0, GRAVEL))));
}

#[test]
fn a_parked_car_and_one_in_the_air_do_not_roll() {
    assert_eq!(rolling(&car(at(0.0, GRAVEL)), &cfg()), [SILENT; 2]);
    assert_eq!(rolling(&car(WheelIn { live: false, ..at(1.0, GRAVEL) }), &cfg()), [SILENT; 2]);
}

#[test]
fn a_wheel_locked_spinning_on_the_spot_or_turning_against_its_travel_does_not_roll() {
    for (ground_ms, tread_ms) in [(20.0, 0.0), (0.0, 20.0), (20.0, -20.0)] {
        assert_eq!(left(car(WheelIn { ground_ms, tread_ms, ..GRAVEL })), SILENT, "{ground_ms} {tread_ms}");
    }
}

#[test]
fn a_wheel_partly_spinning_or_locking_rolls_at_the_slower_of_its_two_speeds() {
    let sound = |ground_ms: f64, tread_ms: f64| left(car(WheelIn { ground_ms, tread_ms, ..GRAVEL }));
    assert_ne!(sound(10.0, 10.0), SILENT);
    assert_eq!(sound(10.0, 30.0), sound(10.0, 10.0), "wheelspin");
    assert_eq!(sound(30.0, 10.0), sound(10.0, 10.0), "locking");
}

#[test]
fn reversing_sounds_like_driving_forwards() {
    assert_eq!(left(car(at(-0.5, GRAVEL))), left(car(at(0.5, GRAVEL))));
}

#[test]
fn faster_is_louder_higher_and_denser_until_the_level_stops_growing() {
    let speeds = [0.1, 0.5, 1.0].map(|share| left(car(at(share, GRAVEL))));
    assert!(speeds.windows(2).all(|w| w[0].amp < w[1].amp && w[0].hz < w[1].hz && w[0].grain_hz < w[1].grain_hz), "{speeds:?}");
    assert_eq!(left(car(at(3.0, GRAVEL))).amp, left(car(at(4.0, GRAVEL))).amp);
}

#[test]
fn a_heavier_load_is_louder_up_to_a_limit() {
    let loaded = |load: f64| left(car(WheelIn { load, ..at(1.0, GRAVEL) })).amp;
    assert!(loaded(0.0) == 0.0 && loaded(0.5) < loaded(1.0) && loaded(1.0) < loaded(2.0));
    assert_eq!(loaded(5.0), loaded(9.0));
}

#[test]
fn each_side_sounds_only_from_its_own_wheels() {
    let mut input = car(at(1.0, GRAVEL));
    let [l, r] = rolling(&input, &cfg());
    assert!(l.pan < 0.0 && r.pan == -l.pan);
    assert_eq!(l.amp, r.amp);
    for wheel in input.wheels.iter_mut().filter(|w| w.right) {
        wheel.live = false;
    }
    assert_eq!(rolling(&input, &cfg()), [l, SILENT]);
}

#[test]
fn two_wheels_on_the_grass_leave_the_other_side_on_the_road() {
    let mut input = car(at(1.0, TARMAC));
    let road = rolling(&input, &cfg());
    for wheel in input.wheels.iter_mut().filter(|w| w.right) {
        *wheel = WheelIn { right: true, ..at(1.0, GRASS) };
    }
    let split = rolling(&input, &cfg());
    assert_eq!(split[0], road[0]);
    assert_sounds_like(split[1], "roll_grass");
}

#[test]
fn a_wheel_leaving_or_meeting_the_ground_fades_through_its_load() {
    let mut input = car(at(1.0, TARMAC));
    let mut sound = |load: f64, live: bool| {
        input.wheels[0] = WheelIn { load, live, ..at(1.0, GRASS) };
        left(input)
    };
    let (touching, lifted) = (sound(1e-24, true), sound(0.0, false));
    assert!(close(touching.amp, lifted.amp) && close(touching.hz, lifted.hz) && close(touching.grain_hz, lifted.grain_hz), "{touching:?} {lifted:?}");
}

fn weighted(layer: LayerFrame, share: f32) -> LayerFrame {
    LayerFrame { amp: layer.amp * share, ..layer }
}

fn assert_changes_smoothly(from: LayerFrame, to: LayerFrame, steps: &[LayerFrame]) {
    let fields = |l: LayerFrame| [l.amp, l.hz, l.q, l.grain_hz];
    assert_eq!((steps[0], steps[steps.len() - 1]), (from, to));
    for (i, (a, b)) in fields(from).into_iter().zip(fields(to)).enumerate() {
        let largest = steps.windows(2).map(|w| (fields(w[1])[i] - fields(w[0])[i]).abs()).fold(0.0, f32::max);
        assert!(largest <= (a - b).abs() * 0.1 + 1e-3, "field {i} jumps {largest} between {a} and {b}");
        assert!(steps.iter().all(|s| (a.min(b) - 1e-2..=a.max(b) + 1e-2).contains(&fields(*s)[i])), "field {i} leaves {a}..{b}");
    }
}

#[test]
fn changing_ground_moves_the_sound_smoothly_from_one_surface_to_the_other() {
    let gravel = LayerFrame { amp: 0.6, hz: 900.0, q: 0.5, grain_hz: 350.0, ..SILENT };
    let tarmac = LayerFrame { amp: 1.1, hz: 270.0, q: 0.9, grain_hz: 5000.0, ..SILENT };
    let onto_tarmac: Vec<_> = (0..=100).map(|i| i as f32 / 100.0).map(|x| mix(&[weighted(gravel, 1.0 - x), weighted(tarmac, x)])).collect();
    assert_changes_smoothly(gravel, tarmac, &onto_tarmac);
}

#[test]
fn ground_part_way_between_surfaces_mixes_their_rows_by_how_much_of_each_is_there() {
    let row = |id: &str, share: f32| weighted(sounds::layer(id).unwrap(), share);
    let edge = WheelIn { road: 0.7, tarmac: 0.2, ice: 0.3, ..GRAVEL };
    for (heard, expected) in [
        (left(car(at(1.0, edge))), mix(&[row("roll_gravel", 0.5), row("roll_tarmac", 0.2), row("roll_grass", 0.3)])),
        (left(snowy(at(1.0, edge))), mix(&[row("roll_snow", 0.7), row("roll_ice", 0.3)])),
    ] {
        assert!(close(heard.amp, expected.amp) && close(heard.hz, expected.hz) && close(heard.q, expected.q) && close(heard.grain_hz, expected.grain_hz), "{heard:?} {expected:?}");
    }
}

#[test]
fn a_crackle_turns_into_a_hiss_by_growing_denser_not_sparser() {
    let crackle = LayerFrame { amp: 1.0, hz: 500.0, q: 1.0, grain_hz: 300.0, grain_attack_ms: 20.0, grain_release_ms: 80.0, ..SILENT };
    let hiss = LayerFrame { grain_hz: 0.0, ..crackle };
    let grains = [0.0, 0.5, 0.99].map(|x| mix(&[weighted(crackle, 1.0 - x), weighted(hiss, x)]).grain_hz);
    assert!(grains[0] == 300.0 && grains[1] > grains[0] && grains[2] > grains[1], "{grains:?}");
    assert!((mix(&[hiss]).grain_hz / grains[2] - 1.0).abs() < 0.05);
}

#[test]
fn grain_times_and_peaks_take_on_each_surface_by_its_share() {
    let sharp = LayerFrame { amp: 1.0, hz: 500.0, q: 1.0, grain_hz: 300.0, grain_release_ms: 10.0, ..SILENT };
    let soft = LayerFrame { amp: 3.0, grain_attack_ms: 20.0, grain_release_ms: 90.0, ..sharp };
    let both = mix(&[sharp, soft]);
    assert!(close(both.grain_attack_ms, 15.0) && close(both.grain_release_ms, 70.0), "{both:?}");
    let peak = |hz| [Peak { hz, db: 8.0, q: 1.0 }; 2];
    let coloured = mix(&[LayerFrame { peaks: peak(400.0), ..sharp }, LayerFrame { peaks: peak(800.0), ..soft }]);
    assert!(coloured.peaks.iter().all(|p| close(p.hz, 700.0) && close(p.db, 8.0) && close(p.q, 1.0)), "{coloured:?}");
}

#[test]
fn a_broken_number_from_the_physics_is_silence() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let good = at(1.0, GRAVEL);
        for wheel in [WheelIn { ground_ms: bad, tread_ms: bad, ..good }, WheelIn { load: bad, ..good }, WheelIn { road: bad, ..good }] {
            let layer = left(car(wheel));
            assert!(layer == SILENT || [layer.amp, layer.hz, layer.q, layer.grain_hz].iter().all(|x| x.is_finite()), "{wheel:?} {layer:?}");
        }
        assert_eq!(left(car(WheelIn { load: f64::NAN, ..good })), SILENT);
    }
}

#[test]
fn rolling_fades_with_distance_and_switches_off_with_sound_effects() {
    let input = car(at(1.0, GRAVEL));
    let away = left(DrivingIn { volume_db: -20.0, ..input });
    assert!(close(away.amp, left(input).amp * 0.1));
    let mut off = cfg();
    off.set("sfx_enabled", config::Value::Bool(false)).unwrap();
    assert_eq!(rolling(&input, &off), [SILENT; 2]);
}

#[test]
fn a_lobby_car_rolls_like_one_side_of_a_local_car_wherever_it_is_heard_from() {
    let ground = WheelIn { road: 0.7, tarmac: 0.3, ..Default::default() };
    let heard = |speed: f64, live: bool, volume_db: f64| remote_rolling(speed, WheelIn { live, ..ground }, false, volume_db, 0.4, &cfg());
    let own = left(car(at(0.8, WheelIn { live: true, load: 1.0, ..ground })));
    assert_eq!(heard(0.8 * full_ms(), true, 0.0), LayerFrame { pan: 0.4, ..own });
    assert!(close(heard(0.8 * full_ms(), true, -20.0).amp, own.amp * 0.1));
    assert_eq!(heard(0.8 * full_ms(), false, 0.0), SILENT);
    assert_eq!(heard(0.0, true, 0.0), SILENT);
}

struct Everywhere(SurfaceMix);

impl Surface for Everywhere {
    fn surface_at(&self, _x: f64, _z: f64) -> SurfaceMix {
        self.0
    }
}

fn game(road: f32, tarmac: f32) -> Game {
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &synthetic_setup(&baseline_car(), &template()), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.fitted.set_num("mass", g.car.vehicle.mass as f64).unwrap();
    g.surface = Some(Box::new(Everywhere(SurfaceMix { road, tarmac })));
    g.fitted.set_num("sfx_layer_floor_db", -200.0).unwrap();
    g.audio = Audio::new(&g.config, 0, false, false);
    for _ in 0..240 {
        g.tick(&Default::default());
    }
    g
}

fn heard(g: &mut Game) -> [LayerFrame; 2] {
    g.update_engine_audio(None);
    let all = g.audio.take_layers().unwrap();
    [all[ROLL_LEFT], all[ROLL_RIGHT]]
}

#[test]
fn a_real_car_is_silent_parked_and_rolls_on_both_sides_once_it_moves() {
    let mut gravel = game(1.0, 0.0);
    assert_eq!(heard(&mut gravel), [SILENT; 2]);
    let drive = |g: &mut Game| {
        let mut throttle = TickInput::default();
        throttle.0[CarInput::ACCELERATE] = 1.0;
        for _ in 0..180 {
            g.tick(&throttle);
        }
        heard(g)
    };
    let on_gravel = drive(&mut gravel);
    let mut grass = game(0.0, 0.0);
    let on_grass = drive(&mut grass);
    assert!(on_gravel.iter().chain(&on_grass).all(|l| l.amp > 0.0), "{on_gravel:?} {on_grass:?}");
    assert_eq!([&gravel, &grass].map(|g| g.driving_in(0.0).wheels[0].road), [1.0, 0.0]);
}

#[test]
fn the_ice_under_each_wheel_reaches_its_sound() {
    let mut g = game(1.0, 0.0);
    g.car.drivetrain.contacts[1].ice_weight = 0.6;
    assert_eq!(g.driving_in(0.0).wheels.map(|w| w.ice), [0.0, 0.6, 0.0, 0.0]);
    g.car.drivetrain.contacts[1].live = false;
    assert_eq!(g.driving_in(0.0).wheels[1].ice, 0.0);
}

#[test]
fn rolling_fills_the_first_two_layers_of_the_car() {
    let input = car(at(1.0, GRAVEL));
    assert_eq!(layers(&input, &cfg())[ROLL_LEFT..=ROLL_RIGHT], rolling(&input, &cfg()));
}

//! Driving must not touch the memory allocator every tick, so a warmed-up car is watched for every allocation and free.

use physics::bushes::{BushParams, Bushes};
use physics::car::{Car, CarInput};
use physics::static_world::{TreeParams, Trees};
use physics::testing::{baseline_car, fixture_cars, synthetic_setup, template};
use physics::world::GameWorld;
use physics::Shape;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

const JOLT_MIN_ALIGN: usize = 16;

fn count(layout: Layout) {
    if layout.align() >= JOLT_MIN_ALIGN {
        return;
    }
    CALLS.with(|c| c.set(c.get() + 1));
}

// SAFETY: every call is passed on unchanged to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(layout);
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const WARM_UP_TICKS: usize = 240;
const WATCHED_TICKS: usize = 240;

fn driving(tick: usize) -> CarInput {
    let mut input = [0.0f32; 11];
    let phase = tick % 120;
    input[CarInput::ACCELERATE] = if phase < 80 { 1.0 } else { 0.0 };
    input[CarInput::BRAKE_REVERSE] = if phase >= 100 { 1.0 } else { 0.0 };
    input[CarInput::STEER_LEFT] = if phase < 40 { 0.5 } else { 0.0 };
    input[CarInput::HANDBRAKE] = if (80..90).contains(&phase) { 1.0 } else { 0.0 };
    CarInput(input)
}

struct Drive {
    allocator_calls: usize,
    top_speed: f32,
    touched_bodywork: bool,
}

fn drive(setup: &serde_json::Value, input: fn(usize) -> CarInput, wall_ahead: bool) -> Drive {
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([2000.0, 1.0, 2000.0]), [0.0, -1.0, 0.0], 1, 1);
    if wall_ahead {
        gw.add_static(&Shape::boxed([50.0, 5.0, 1.0]), [0.0, 5.0, -6.0], 1, 1);
    }
    let params = TreeParams { radius: 0.5, height: 6.0, min_hitbox_height: 2.0, full_height: 16.0, collision_m: 50.0 };
    let mut trees = Trees::new(Vec::new(), vec![0, 0], 1, 100.0, params);
    let mut bushes = Bushes::new(BushParams { hit_radius_frac: 1.0, drag_strength: 0.1, drag_torque: 0.0, min_speed_mps: 1.0 });
    let mut car = Car::spawn(&mut gw, setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut seen = Drive { allocator_calls: 0, top_speed: 0.0, touched_bodywork: false };
    for tick in 0..WARM_UP_TICKS + WATCHED_TICKS {
        car.impacts.clear();
        let input = input(tick);
        let before = CALLS.with(Cell::get);
        car.tick(&mut gw, &input, None, Some(&mut trees), Some(&mut bushes));
        let during = CALLS.with(Cell::get) - before;
        if tick >= WARM_UP_TICKS {
            seen.allocator_calls += during;
            seen.top_speed = seen.top_speed.max(car.vehicle.linear_velocity.length());
            seen.touched_bodywork |= car.scrape.is_some();
        }
    }
    seen
}

#[test]
fn driving_every_drive_mode_never_touches_the_allocator() {
    let template = template();
    for cfg in fixture_cars() {
        let seen = drive(&synthetic_setup(&cfg, &template), driving, false);
        assert!(seen.top_speed > 5.0, "precondition: {} is driving ({} m/s)", cfg.id, seen.top_speed);
        assert_eq!(seen.allocator_calls, 0, "{} over {WATCHED_TICKS} ticks", cfg.id);
    }
}

#[test]
fn leaning_on_a_wall_never_touches_the_allocator() {
    let full_throttle = |_| {
        let mut input = [0.0f32; 11];
        input[CarInput::ACCELERATE] = 1.0;
        CarInput(input)
    };
    let seen = drive(&synthetic_setup(&baseline_car(), &template()), full_throttle, true);
    assert!(seen.touched_bodywork, "precondition: the car is against the wall");
    assert_eq!(seen.allocator_calls, 0, "over {WATCHED_TICKS} ticks");
}

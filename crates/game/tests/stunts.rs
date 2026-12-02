//! Stunt money (`world_systems::stunts`): what starts, ends and spoils each one, on its own tuning.

use config::{Config, Value};
use game::world_systems::stunts::{Payout, Reading, Stunts};

const DT: f64 = 0.1;

fn cfg() -> Config {
    let mut c = Config::defaults();
    for (k, v) in [
        ("stunt_drift_min_angle_deg", 10.0),
        ("stunt_drift_min_speed_mps", 5.0),
        ("stunt_drift_money_per_s", 10.0),
        ("stunt_reverse_max_angle_deg", 165.0),
        ("stunt_reverse_money_per_s", 200.0),
        ("stunt_reverse_min_s", 0.45),
        ("stunt_fast_speed_mps", 50.0),
        ("stunt_fast_money_per_s", 20.0),
        ("stunt_min_s", 0.95),
        ("stunt_grace_s", 0.25),
        ("stunt_jump_money_per_s", 100.0),
        ("stunt_jump_min_s", 0.25),
        ("stunt_near_miss_radius_m", 2.0),
        ("stunt_near_miss_min_speed_mps", 10.0),
        ("stunt_near_miss_money", 100.0),
        ("stunt_near_miss_max_money", 300.0),
        ("stunt_bowling_money", 30.0),
    ] {
        c.set(k, Value::Float(v)).unwrap();
    }
    c
}

fn cruise() -> Reading {
    Reading { speed: 20.0, wheels_down: 4, ..Default::default() }
}

fn drift() -> Reading {
    Reading { slip: 0.5, ..cruise() }
}

fn beside(gap: f64) -> Reading {
    Reading { near: [(7, gap)].into(), ..cruise() }
}

fn run(s: &mut Stunts, r: &Reading, ticks: usize) -> Vec<Payout> {
    (0..ticks).flat_map(|_| s.step(DT, r, &cfg())).collect()
}

#[test]
fn a_drift_pays_for_its_length_once_it_ends_and_a_short_gap_does_not_end_it() {
    let mut s = Stunts::default();
    assert!(run(&mut s, &drift(), 10).is_empty(), "nothing while it lasts");
    assert!(run(&mut s, &cruise(), 2).is_empty());
    assert!(run(&mut s, &drift(), 10).is_empty());
    assert_eq!(run(&mut s, &cruise(), 10), [Payout { label: "Drift", money: 20 }]);
}

#[test]
fn a_short_drift_or_one_with_wheels_up_pays_nothing() {
    let mut s = Stunts::default();
    run(&mut s, &drift(), 5);
    assert!(run(&mut s, &cruise(), 10).is_empty());
    run(&mut s, &Reading { wheels_down: 2, slip: 0.5, speed: 20.0, ..Default::default() }, 20);
    assert!(run(&mut s, &cruise(), 10).iter().all(|p| p.label != "Drift"));
}

#[test]
fn a_reverse_entry_pays_only_if_recovered_and_straight_reversing_never_does() {
    let go = |slip, after: Reading| {
        let mut s = Stunts::default();
        run(&mut s, &Reading { slip, ..cruise() }, 10);
        run(&mut s, &after, 10)
    };
    assert_eq!(go(2.0, cruise()), [Payout { label: "Reverse entry", money: 200 }]);
    assert!(go(2.0, Reading { speed: 1.0, ..cruise() }).is_empty(), "spun to a stop");
    assert!(go(std::f64::consts::PI, cruise()).is_empty(), "just reversing");
}

#[test]
fn speed_pays_when_the_car_slows() {
    let mut s = Stunts::default();
    assert!(run(&mut s, &Reading { speed: 60.0, ..cruise() }, 20).is_empty());
    assert_eq!(run(&mut s, &cruise(), 10), [Payout { label: "Speed", money: 40 }]);
}

#[test]
fn a_jump_pays_on_landing_but_dropping_in_does_not() {
    let air = Reading { wheels_down: 0, ..cruise() };
    let mut s = Stunts::default();
    run(&mut s, &air, 10);
    assert!(run(&mut s, &cruise(), 10).is_empty(), "never stood on its wheels before");
    run(&mut s, &air, 10);
    s.hit();
    assert_eq!(run(&mut s, &cruise(), 10), [Payout { label: "Jump", money: 100 }], "the landing's own hit does not spoil it");
}

#[test]
fn a_wheel_still_on_the_ground_is_not_a_jump() {
    let mut s = Stunts::default();
    run(&mut s, &cruise(), 5);
    for wheels_down in 1..4 {
        run(&mut s, &Reading { wheels_down, ..cruise() }, 10);
        assert!(run(&mut s, &cruise(), 10).is_empty());
    }
}

#[test]
fn a_tree_pays_once_passed_and_more_the_closer_it_came() {
    let pay = |gaps: &[f64]| {
        let mut s = Stunts::default();
        for &g in gaps {
            assert!(run(&mut s, &beside(g), 1).is_empty(), "not passed yet");
        }
        let out = run(&mut s, &cruise(), 5);
        assert_eq!(out.len(), 1);
        out[0].money
    };
    assert_eq!(pay(&[2.0]), 100);
    assert_eq!(pay(&[1.5, 0.0, 1.5]), 300);
    assert_eq!(pay(&[1.0]), 200);
}

#[test]
fn a_hit_spoils_the_drift_and_the_tree_and_a_slow_pass_pays_nothing() {
    let mut s = Stunts::default();
    run(&mut s, &Reading { slip: 0.5, ..beside(1.0) }, 20);
    s.hit();
    assert!(run(&mut s, &cruise(), 10).is_empty());
    run(&mut s, &Reading { speed: 5.0, ..beside(1.0) }, 3);
    assert!(run(&mut s, &cruise(), 10).is_empty());
}

#[test]
fn a_run_of_spectators_pays_once_per_head_and_a_hit_does_not_spoil_it() {
    let mut s = Stunts::default();
    let hit = |n| Reading { knocked: n, ..cruise() };
    assert!(run(&mut s, &hit(2), 1).is_empty());
    assert!(run(&mut s, &cruise(), 2).is_empty());
    assert!(run(&mut s, &hit(1), 1).is_empty());
    s.hit();
    assert_eq!(run(&mut s, &cruise(), 10), [Payout { label: "Bowling", money: 90 }]);
}

#[test]
fn being_moved_elsewhere_drops_everything_under_way() {
    let mut s = Stunts::default();
    run(&mut s, &Reading { slip: 0.5, speed: 60.0, ..beside(1.0) }, 20);
    s.reset();
    assert!(run(&mut s, &cruise(), 10).is_empty());
}

#[test]
fn a_message_shows_until_its_time_is_up() {
    let mut s = Stunts::default();
    s.say("Jump".into(), 0.3);
    s.fade(0.2);
    assert_eq!(s.message(), Some("Jump"));
    s.fade(0.2);
    assert_eq!(s.message(), None);
}

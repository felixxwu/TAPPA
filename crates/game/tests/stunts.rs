//! Stunt money (`world_systems::stunts`): what starts, ends and spoils each one, on its own tuning.

use config::{Config, Value};
use game::world_systems::run::stats::Stats;
use game::world_systems::stunts::{Ended, Payout, Reading, Stunts};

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
        ("stunt_spin_money", 500.0),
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

fn turn(s: &mut Stunts, from_deg: f64, to_deg: f64, base: &Reading) -> Vec<Payout> {
    let step = 20.0 * (to_deg - from_deg).signum();
    let ticks = ((to_deg - from_deg) / step).round() as i32;
    (0..=ticks)
        .flat_map(|i| {
            let slip = gdcompat::wrapf((from_deg + step * f64::from(i)).to_radians(), -std::f64::consts::PI, std::f64::consts::PI);
            s.step(DT, &Reading { slip, ..base.clone() }, &cfg())
        })
        .collect()
}

#[test]
fn a_full_turn_pays_once_it_ends_and_twice_round_pays_double_with_no_drift_or_reverse_entry_on_top() {
    for (to, paid) in [(360.0, ("360", 500)), (-360.0, ("360", 500)), (720.0, ("720", 1000)), (345.0, ("360", 500))] {
        let mut s = Stunts::default();
        assert!(turn(&mut s, 0.0, to, &cruise()).is_empty(), "{to}: nothing while it turns");
        assert_eq!(run(&mut s, &cruise(), 10), [Payout { label: paid.0, money: paid.1 }], "{to}");
        assert!(run(&mut s, &cruise(), 10).is_empty(), "{to}: paid once");
    }
}

#[test]
fn a_turn_undone_halfway_starts_the_count_again() {
    let mut s = Stunts::default();
    let mut paid = turn(&mut s, 0.0, 200.0, &cruise());
    paid.extend(turn(&mut s, 200.0, 0.0, &cruise()));
    paid.extend(run(&mut s, &cruise(), 10));
    assert!(paid.iter().all(|p| p.label != "360"), "{paid:?}");
    assert!(turn(&mut s, 0.0, -360.0, &cruise()).is_empty());
    assert_eq!(run(&mut s, &cruise(), 10), [Payout { label: "360", money: 500 }]);
}

#[test]
fn a_car_that_was_reversing_and_spins_to_face_forward_has_not_turned_all_the_way() {
    for to in [0.0, 360.0] {
        let mut s = Stunts::default();
        let mut paid = run(&mut s, &Reading { slip: std::f64::consts::PI, ..cruise() }, 10);
        paid.extend(turn(&mut s, 180.0, to, &cruise()));
        paid.extend(run(&mut s, &cruise(), 10));
        assert!(paid.iter().all(|p| p.label != "360"), "{paid:?}");
    }
}

#[test]
fn a_spin_needs_speed_no_hit_and_the_right_way_up() {
    let paid = |spoil: &dyn Fn(&mut Stunts), base: Reading| {
        let mut s = Stunts::default();
        run(&mut s, &cruise(), 10);
        let mut out = turn(&mut s, 0.0, 200.0, &base);
        spoil(&mut s);
        out.extend(turn(&mut s, 220.0, 360.0, &base));
        out.extend(run(&mut s, &cruise(), 10));
        out.iter().any(|p| p.label == "360")
    };
    assert!(paid(&|_| {}, cruise()));
    assert!(!paid(&|_| {}, Reading { speed: 4.0, ..cruise() }), "too slow");
    assert!(!paid(&|_| {}, Reading { tipped: true, ..cruise() }), "rolling over");
    assert!(!paid(&Stunts::hit, cruise()), "crashed");
    assert!(!paid(&Stunts::reset, cruise()), "put back on the road");
}

#[test]
fn a_spin_in_the_air_survives_its_landing_and_pays_with_the_jump() {
    let mut s = Stunts::default();
    run(&mut s, &cruise(), 10);
    let mut paid = turn(&mut s, 0.0, 360.0, &Reading { wheels_down: 0, ..cruise() });
    s.hit();
    paid.extend(run(&mut s, &cruise(), 10));
    let mut labels: Vec<_> = paid.iter().map(|p| p.label).collect();
    labels.sort();
    assert_eq!(labels, ["360", "Jump"]);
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
fn settling_ends_and_pays_everything_under_way_once() {
    let mut s = Stunts::default();
    let busy = Reading { slip: 0.5, speed: 60.0, ..beside(2.0) };
    run(&mut s, &busy, 9);
    run(&mut s, &Reading { knocked: 1, ..busy }, 1);
    let mut paid: Vec<_> = s.settle(&cfg()).iter().map(|p| (p.label, p.money)).collect();
    paid.sort();
    assert_eq!(paid, [("Bowling", 30), ("Drift", 10), ("Near miss", 100), ("Speed", 20)]);
    assert!(s.settle(&cfg()).is_empty());
    run(&mut s, &Reading { wheels_down: 0, ..cruise() }, 10);
    assert_eq!(s.settle(&cfg()), [Payout { label: "Jump", money: 100 }]);
    run(&mut s, &drift(), 5);
    assert!(s.settle(&cfg()).is_empty(), "too short to pay");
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

#[test]
fn a_paid_drift_reports_how_long_and_how_far_and_a_jump_too() {
    let mut s = Stunts::default();
    let mut ended = Vec::new();
    for r in [drift(), cruise(), drift(), cruise()] {
        for _ in 0..10 {
            s.step(DT, &r, &cfg());
            ended.extend(s.ended.iter().copied());
        }
    }
    assert!(ended.iter().all(|e| e.label == "Drift" && e.metres > 0.0 && e.seconds >= 0.95), "{ended:?}");
    assert_eq!(ended.len(), 2);
    let air = Reading { wheels_down: 0, ..cruise() };
    run(&mut s, &cruise(), 2);
    for _ in 0..5 {
        s.step(DT, &air, &cfg());
    }
    let mut jumps = Vec::new();
    for _ in 0..5 {
        s.step(DT, &cruise(), &cfg());
        jumps.extend(s.ended.iter().copied());
    }
    assert_eq!(jumps.len(), 1);
    assert_eq!(jumps[0].label, "Jump");
    assert!(jumps[0].metres > 0.0 && jumps[0].seconds >= 0.25);
}

#[test]
fn a_spoiled_drift_leaves_nothing_to_report() {
    let mut s = Stunts::default();
    run(&mut s, &drift(), 10);
    s.hit();
    run(&mut s, &cruise(), 10);
    assert!(s.ended.is_empty());
}

#[test]
fn stats_add_counts_and_keep_the_best() {
    let mut st = Stats::default();
    let drift = |seconds, metres, money| Ended { label: "Drift", seconds, metres, money };
    st.stunts(&[Payout { label: "Drift", money: 20 }], &[drift(2.0, 40.0, 20)]);
    st.stunts(&[Payout { label: "Drift", money: 50 }, Payout { label: "Near miss", money: 100 }], &[drift(1.0, 90.0, 50)]);
    st.stunts(&[Payout { label: "Jump", money: 30 }], &[Ended { label: "Jump", seconds: 1.5, metres: 30.0, money: 30 }]);
    assert_eq!((st.get("drifts"), st.get("jumps"), st.get("near_misses")), (2.0, 1.0, 1.0));
    assert_eq!((st.get("drift_best_s"), st.get("drift_best_m"), st.get("drift_best_pay")), (2.0, 90.0, 50.0));
    assert_eq!(st.get("drift_total_m"), 130.0);
    assert_eq!(st.get("jump_best_m"), 30.0);
    assert_eq!(st.get("stunt_money"), 200.0);
    st.drove(100.0, 30.0);
    st.drove(50.0, 20.0);
    assert_eq!((st.get("distance_m"), st.get("top_speed_mps")), (150.0, 30.0));
}

#[test]
fn stats_survive_a_save_and_old_saves_load() {
    let mut st = Stats { runs: 3, ..Default::default() };
    st.add("coins", 7.0);
    let json = st.to_json();
    assert_eq!(Stats::from_json(Some(&json)), st);
    let old = serde_json::json!({"runs": 2, "wins": 1});
    let loaded = Stats::from_json(Some(&old));
    assert_eq!((loaded.runs, loaded.get("coins")), (2, 0.0));
}

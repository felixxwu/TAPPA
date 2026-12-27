//! A setting the car reads must be there: a missing or misspelt one stops the game and says its name.

use engine_sim::drivetrain::{engine_config_from_json, DrivetrainConfig};
use engine_sim::geometry::{AxleGeometry, CamberTyre};
use physics::car::{damage_config_from_json, Car, Tuning};
use physics::testing::{baseline_car, synthetic_setup, template};
use physics::world::GameWorld;
use serde_json::Value;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn complaint(read: impl FnOnce()) -> Option<String> {
    let panic = catch_unwind(AssertUnwindSafe(read)).err()?;
    Some(panic.downcast_ref::<String>().cloned().unwrap_or_default())
}

fn assert_names(key: &str, complaint: Option<String>) {
    assert!(complaint.as_ref().is_some_and(|c| c.contains(key)), "{key} is missing and the car said {complaint:?}");
}

#[test]
fn every_number_the_cars_tuning_reads_is_required() {
    let readers: [fn(&Value) -> String; 7] = [
        |c| format!("{:?}", Tuning::from_json(c)),
        |c| format!("{:?}", damage_config_from_json(c)),
        |c| format!("{:?}", AxleGeometry::from_json(c, true)),
        |c| format!("{:?}", AxleGeometry::from_json(c, false)),
        |c| format!("{:?}", CamberTyre::from_json(c)),
        |c| format!("{:?}", DrivetrainConfig::from_json(c, &Value::Null)),
        |c| format!("{:?}", engine_config_from_json(c)),
    ];
    let config = synthetic_setup(&baseline_car(), &template())["config"].clone();
    for read in readers {
        let before = read(&config);
        let mut found = 0;
        for (key, value) in config.as_object().unwrap() {
            let Some(value) = value.as_f64() else { continue };
            let mut changed = config.clone();
            changed[key] = (value + 1.0).into();
            if read(&changed) == before {
                continue;
            }
            found += 1;
            changed.as_object_mut().unwrap().remove(key);
            assert_names(key, complaint(|| drop(read(&changed))));
        }
        assert!(found > 0, "nothing was read for {before}");
    }
}

#[test]
fn the_engines_switches_and_gears_are_required() {
    let config = synthetic_setup(&baseline_car(), &template())["config"].clone();
    for key in ["auto_gearbox", "turbo_enabled", "turbo_antilag", "nitrous_unlimited", "nitrous_heatless", "gear_ratios"] {
        let mut without = config.clone();
        assert!(without.as_object_mut().unwrap().remove(key).is_some(), "{key} is in no setup");
        assert_names(key, complaint(|| drop(engine_config_from_json(&without))));
    }
}

#[test]
fn the_numbers_a_car_is_built_from_are_required() {
    let setup = synthetic_setup(&baseline_car(), &template());
    for key in ["hull_floor_clearance_m", "damping_ratio", "bump_stop_start", "bump_stop_rate", "hidden_bump_travel"] {
        let mut without = setup.clone();
        assert!(without["config"].as_object_mut().unwrap().remove(key).is_some(), "{key} is in no setup");
        assert_names(key, complaint(|| drop(Car::spawn(&mut GameWorld::new(), &without, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1))));
    }
}

//! Plain data the car port's behaviour tests build on: a flat ground plane and synthetic cars, ported from `tests/headless/car_fixtures.gd` and the flat fixture in `sim_test.gd`.

pub const RWD: u8 = 0;
pub const AWD: u8 = 1;
pub const FWD: u8 = 2;

/// An infinite flat floor at height `y`, the `test_track.tscn` fixture reduced to what a test reads.
#[derive(Clone, Copy, Debug)]
pub struct FlatGround {
    pub y: f32,
    pub friction: f32,
}

impl FlatGround {
    pub fn new() -> Self {
        FlatGround { y: 0.0, friction: 1.0 }
    }

    pub fn height_at(&self, _x: f32, _z: f32) -> f32 {
        self.y
    }
}

impl Default for FlatGround {
    fn default() -> Self {
        Self::new()
    }
}

/// The per-car fields the fixture roster authors; tests copy one and override what they exercise.
#[derive(Clone, Debug)]
pub struct CarConfig {
    pub id: &'static str,
    pub max_hp: f64,
    pub mass: f64,
    pub weight_front: f64,
    pub engine_pos: f64,
    pub tire_compound: f64,
    pub drive_mode: u8,
    pub frontal_area: f64,
    pub body: [f32; 3],
    pub cabin: [f32; 3],
    pub cabin_z: f32,
    pub track: f32,
    pub wheelbase: f32,
    pub wheel_radius: f32,
    pub wheel_width_front: f32,
    pub wheel_width_rear: f32,
    pub suspension_travel: f32,
    pub suspension_stiffness: f32,
}

impl CarConfig {
    /// Wheel hardpoints (x, z) in the order FL, FR, RL, RR, with the origin on the body centre.
    pub fn wheel_hardpoints(&self) -> [[f32; 2]; 4] {
        let (hx, hz) = (self.track * 0.5, self.wheelbase * 0.5);
        [[-hx, -hz], [hx, -hz], [-hx, hz], [hx, hz]]
    }
}

/// The four fixture cars from `CarFixtures.cars()`: light RWD, FWD hatch, heavy RWD coupe, AWD.
pub fn fixture_cars() -> [CarConfig; 4] {
    let base = CarConfig {
        id: "fx_light_rwd", max_hp: 800.0, mass: 1050.0, weight_front: 0.50, engine_pos: 0.85, tire_compound: 1.0,
        drive_mode: RWD, frontal_area: 2.0, body: [1.5, 0.50, 3.8], cabin: [1.35, 0.45, 1.40], cabin_z: 0.25,
        track: 1.4, wheelbase: 2.45, wheel_radius: 0.30, wheel_width_front: 0.195, wheel_width_rear: 0.195,
        suspension_travel: 0.42, suspension_stiffness: 10.0,
    };
    [
        base.clone(),
        CarConfig {
            id: "fx_fwd_hatch", max_hp: 950.0, mass: 900.0, weight_front: 0.62, tire_compound: 1.05, drive_mode: FWD,
            body: [1.80, 0.55, 4.30], cabin: [1.45, 0.50, 1.60], cabin_z: 0.10, track: 1.55, wheelbase: 2.60,
            wheel_radius: 0.32, wheel_width_front: 0.235, wheel_width_rear: 0.235, suspension_travel: 0.40,
            suspension_stiffness: 11.0, ..base.clone()
        },
        CarConfig {
            id: "fx_rwd_coupe", max_hp: 1100.0, mass: 1600.0, weight_front: 0.45, engine_pos: 0.40, tire_compound: 1.20,
            body: [1.90, 0.46, 4.50], cabin: [1.45, 0.44, 1.50], cabin_z: 0.10, track: 1.60, wheelbase: 2.60,
            wheel_radius: 0.34, wheel_width_front: 0.245, wheel_width_rear: 0.285, suspension_travel: 0.38,
            suspension_stiffness: 16.0, ..base.clone()
        },
        CarConfig {
            id: "fx_awd", max_hp: 1000.0, mass: 1500.0, weight_front: 0.55, engine_pos: 0.60, tire_compound: 1.15,
            drive_mode: AWD, body: [1.85, 0.50, 4.40], cabin: [1.45, 0.46, 1.55], cabin_z: 0.10, track: 1.60,
            wheelbase: 2.60, wheel_radius: 0.33, wheel_width_front: 0.240, wheel_width_rear: 0.240,
            suspension_travel: 0.40, suspension_stiffness: 13.0, ..base
        },
    ]
}

/// The baseline car `sim_test.gd` settles on the flat track.
pub fn baseline_car() -> CarConfig {
    let [car, ..] = fixture_cars();
    car
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roster_is_well_formed_input() {
        for c in fixture_cars() {
            assert!(c.mass > 0.0 && c.max_hp > 0.0 && c.wheel_radius > 0.0);
            assert!((0.0..=1.0).contains(&c.weight_front));
            let hp = c.wheel_hardpoints();
            assert_eq!(hp[0][0], -hp[1][0]);
            assert!(hp[0][1] < hp[2][1], "front wheels are ahead of the rear (-z is forward)");
        }
    }

    #[test]
    fn flat_ground_is_level_everywhere() {
        let g = FlatGround::new();
        assert_eq!(g.height_at(-50.0, 3.0), g.height_at(80.0, -9.0));
    }
}

//! Reads from the car what its driving sounds depend on.

use super::driving::{DrivingIn, WheelIn};
use crate::Game;

const GRAVITY: f64 = 9.8;

impl Game {
    pub fn driving_in(&self, volume_db: f64) -> DrivingIn {
        DrivingIn {
            speed_ms: self.car.vehicle.linear_velocity.length() as f64,
            snowy: self.car.drivetrain.cfg.deep_snow_depth_m > 0.0,
            volume_db,
            wheels: std::array::from_fn(|i| self.wheel_in(i)),
        }
    }

    fn wheel_in(&self, i: usize) -> WheelIn {
        let drivetrain = &self.car.drivetrain;
        let (Some(spec), Some(contact)) = (drivetrain.specs.get(i), drivetrain.contacts.get(i)) else { return WheelIn::default() };
        let right = spec.hardpoint.x > 0.0;
        let tread_ms = drivetrain.wheel_omega(i) * self.fitted.f64("wheel_radius");
        if !contact.live {
            return WheelIn { right, tread_ms, ..Default::default() };
        }
        WheelIn {
            live: true,
            right,
            ground_ms: contact.v_long,
            tread_ms,
            side_ms: contact.s_lat,
            slip_use: contact.slip_use,
            load: contact.n_force / (self.fitted.f64("mass") * GRAVITY / 4.0),
            road: contact.road_weight,
            tarmac: contact.tarmac_weight,
            ice: contact.ice_weight,
        }
    }
}

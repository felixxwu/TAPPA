//! A bush where it stands: its foot sunk into the slope, its size and its turn, read by the drawn bush and by the one the car drives through so both agree.

use std::f64::consts::TAU;

const SINK_LIMIT: f64 = 1.0 / 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bush {
    pub foot: [f64; 3],
    pub height: f64,
    pub radius: f64,
    pub yaw: f64,
    pub scale: f64,
}

pub struct BushSize {
    pub height: f64,
    pub radius: f64,
}

impl Bush {
    pub fn on_ground([x, z]: [f64; 2], yaw: f64, scale: f64, size: &BushSize, ground: &dyn Fn(f64, f64) -> f64) -> Bush {
        let (height, radius) = (size.height * scale, size.radius * scale);
        let centre = ground(x, z);
        let lowest = (0..8).map(|i| i as f64 * TAU / 8.0).map(|a| ground(x + a.cos() * radius, z + a.sin() * radius)).fold(centre, f64::min);
        Bush { foot: [x, lowest.max(centre - height * SINK_LIMIT), z], height, radius, yaw, scale }
    }

    pub fn top(&self) -> f64 {
        self.foot[1] + self.height
    }

    pub fn row(&self) -> [f32; 12] {
        standing_row(self.foot, self.yaw, self.scale)
    }
}

pub fn standing_row([x, y, z]: [f64; 3], yaw: f64, scale: f64) -> [f32; 12] {
    let (c, s) = (yaw.cos() * scale, yaw.sin() * scale);
    [c, 0.0, s, x, 0.0, scale, 0.0, y, -s, 0.0, c, z].map(|v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::{Bush, BushSize};

    fn foot(height: f64, slope: f64) -> f64 {
        Bush::on_ground([10.0, 0.0], 0.0, 1.0, &BushSize { height, radius: 1.0 }, &|x, _| x * slope).foot[1]
    }

    #[test]
    fn a_bush_on_a_slope_sits_at_the_lowest_ground_under_its_rim() {
        assert!((foot(27.0, 0.5) - 4.5).abs() < 1e-9);
        assert_eq!(foot(27.0, 0.0), 0.0, "flat ground: no sinking");
    }

    #[test]
    fn a_bush_on_a_steep_bank_keeps_two_thirds_of_its_height_above_ground() {
        assert!((foot(0.6, 2.0) - 19.8).abs() < 1e-9);
    }
}

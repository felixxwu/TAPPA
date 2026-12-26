//! How far a tyre can rise in its wheel arch before it shows through the bodywork.

use crate::aero::Body;

const ACROSS: usize = 9;
const ALONG: usize = 17;
const REACH: f32 = 0.8;

pub struct Tyre {
    pub hub: [f32; 3],
    pub radius: f32,
    pub width: f32,
}

pub fn room(body: &Body, tyre: &Tyre) -> f32 {
    let outwards = tyre.hub[0].signum();
    let mut room = f32::INFINITY;
    for i in 0..ALONG {
        let dz = tyre.radius * REACH * (2.0 * i as f32 / (ALONG - 1) as f32 - 1.0);
        let crown = tyre.hub[1] + (tyre.radius * tyre.radius - dz * dz).sqrt();
        let mut lip = f32::INFINITY;
        for j in 0..ACROSS {
            let x = tyre.hub[0] + outwards * tyre.width * (j as f32 / (ACROSS - 1) as f32 - 0.5);
            let over: Vec<f32> = body.column(x as f64, (tyre.hub[2] + dz) as f64).iter().map(|y| *y as f32).filter(|y| *y > tyre.hub[1]).collect();
            let skin = over.iter().copied().reduce(f32::max).unwrap_or(lip);
            lip = over.iter().copied().reduce(f32::min).unwrap_or(lip);
            room = room.min(skin - crown);
        }
    }
    room.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYRE: Tyre = Tyre { hub: [0.7, 0.0, 1.2], radius: 0.3, width: 0.2 };

    fn sheet(x: [f32; 2], y: [f32; 2]) -> Vec<f32> {
        let p = |i: usize, z: f32| [x[i], y[i], z];
        [p(0, 0.0), p(1, 0.0), p(1, 3.0), p(0, 0.0), p(1, 3.0), p(0, 3.0)].concat()
    }

    fn near(got: f32, want: f32) {
        assert!((got - want).abs() < 0.005, "{got} is not {want}");
    }

    #[test]
    fn a_covered_tyre_can_pass_the_liner_but_not_the_wing_above_it() {
        let body = [sheet([0.0, 1.0], [0.35, 0.35]), sheet([0.0, 1.0], [0.5, 0.5])].concat();
        near(room(&Body(&body), &TYRE), 0.2);
    }

    #[test]
    fn a_wing_falling_away_outwards_stops_the_tyres_outer_edge_first() {
        near(room(&Body(&sheet([0.0, 1.0], [0.8, 0.3])), &TYRE), 0.1);
    }

    #[test]
    fn a_tyre_standing_proud_of_the_wing_stops_under_the_arch_lip() {
        let body = [sheet([0.0, 0.75], [0.35, 0.35]), sheet([0.0, 0.75], [0.5, 0.5])].concat();
        near(room(&Body(&body), &TYRE), 0.05);
        let mirrored: Vec<f32> = body.chunks_exact(3).flat_map(|p| [-p[0], p[1], p[2]]).collect();
        near(room(&Body(&mirrored), &Tyre { hub: [-0.7, 0.0, 1.2], ..TYRE }), 0.05);
    }

    #[test]
    fn a_body_already_touching_the_tyre_leaves_no_room() {
        assert_eq!(room(&Body(&sheet([0.0, 1.0], [0.25, 0.25])), &TYRE), 0.0);
    }

    #[test]
    fn a_floor_under_the_hub_does_not_hold_the_tyre_and_an_open_wheel_is_free() {
        assert_eq!(room(&Body(&sheet([0.0, 1.0], [-0.1, -0.1])), &TYRE), f32::INFINITY);
    }
}

//! The number rules the level queries keep so they agree with the baked level data: scalars are f64, Vector2/3/4 components are f32.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub basis: [[f32; 3]; 3],
    pub origin: [f32; 3],
}

pub fn lerpf(a: f64, b: f64, w: f64) -> f64 {
    a + (b - a) * w
}

pub fn smoothstep(from: f64, to: f64, s: f64) -> f64 {
    if from == to {
        return if s <= from { 0.0 } else { 1.0 };
    }
    let t = ((s - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn len2(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

pub fn normalized(v: [f32; 3]) -> [f32; 3] {
    let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if l2 == 0.0 {
        return [0.0; 3];
    }
    let l = l2.sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn zero_approx(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.abs() < 1e-5)
}

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub fn looking_at(target: [f32; 3], up: [f32; 3]) -> [[f32; 3]; 3] {
    if zero_approx(target) || zero_approx(up) {
        return IDENTITY;
    }
    let t = normalized(target);
    let z = [-t[0], -t[1], -t[2]];
    let x = cross(up, z);
    if zero_approx(x) {
        return IDENTITY;
    }
    let x = normalized(x);
    let y = cross(z, x);
    [x, y, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_at_points_minus_z_at_the_target_with_x_y_z_axes_in_order() {
        let [x, y, z] = looking_at([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert_eq!(z, [-1.0, 0.0, 0.0]);
        assert_eq!(y, [0.0, 1.0, 0.0]);
        assert_eq!(x, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn looking_at_a_zero_or_vertical_target_gives_the_identity() {
        assert_eq!(looking_at([0.0; 3], [0.0, 1.0, 0.0]), IDENTITY);
        assert_eq!(looking_at([0.0, 5.0, 0.0], [0.0, 1.0, 0.0]), IDENTITY);
    }

    #[test]
    fn smoothstep_with_equal_bounds_is_a_step_and_never_nan() {
        assert_eq!(smoothstep(2.0, 2.0, 1.0), 0.0);
        assert_eq!(smoothstep(2.0, 2.0, 2.0), 0.0);
        assert_eq!(smoothstep(2.0, 2.0, 2.5), 1.0);
    }
}

//! Knocked-over spectators: one dynamic capsule per person, set up like `spectator_group.gd _build_ragdoll`.
use crate::world::{DynamicRules, GodotWorld};
use crate::{BodySpec, Shape};

/// The capsule and collision bits of a ragdoll body (`GameConfig.spectator_params`: `ragdoll_mass_kg`, layer `1 << 4`, mask 1).
#[derive(Clone, Copy, Debug)]
pub struct RagdollSpec {
    pub radius: f32,
    /// Full capsule length including both caps, like `CapsuleShape3D.height` (at least `2 * radius`).
    pub height: f32,
    pub mass: f32,
    pub layer: u32,
    pub mask: u32,
}

impl RagdollSpec {
    pub fn new(radius: f32, height: f32, mass: f32) -> RagdollSpec {
        RagdollSpec { radius, height: height.max(radius * 2.0), mass, layer: 1 << 4, mask: 1 }
    }
}

/// A ragdoll's pose as Godot's `RigidBody3D` would report it.
#[derive(Clone, Copy, Debug)]
pub struct RagdollPose {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub linear_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub sleeping: bool,
}

/// Owns the shared capsule shape and creates, reads and removes ragdoll bodies in a `GodotWorld`.
pub struct Ragdolls {
    spec: RagdollSpec,
    shape: Shape,
}

/// `RigidBody3D` default damping (`project.godot` leaves `default_linear_damp` and `default_angular_damp` at 0.1).
const RULES: DynamicRules = DynamicRules { linear_damp: 0.1, angular_damp: 0.1, gravity_scale: 1.0 };

impl Ragdolls {
    pub fn new(spec: RagdollSpec) -> Ragdolls {
        Ragdolls { shape: Shape::capsule(spec.radius, spec.height), spec }
    }

    /// Body origin height for a capsule standing on `ground` (`SpectatorGroup.ragdoll_body_y`): the origin is the capsule centre.
    pub fn body_y(&self, ground: f32) -> f32 {
        ground + self.spec.height * 0.5
    }

    /// Adds an upright body at `pos` (origin = capsule centre) with the given velocities and returns its id.
    pub fn spawn(&self, gw: &mut GodotWorld, pos: [f32; 3], linear_velocity: [f32; 3], angular_velocity: [f32; 3]) -> u32 {
        let spec = BodySpec { layer: self.spec.layer, mask: self.spec.mask, mass: self.spec.mass, ..BodySpec::default() };
        let rot = [0.0, 0.0, 0.0, 1.0];
        let id = gw.add_dynamic(&self.shape, pos, rot, spec, RULES);
        gw.world.set_body_state(id, pos, rot, linear_velocity, angular_velocity);
        id
    }

    pub fn pose(&self, gw: &GodotWorld, id: u32) -> RagdollPose {
        let s = gw.world.body_state(id);
        RagdollPose { pos: [s[0], s[1], s[2]], rot: [s[3], s[4], s[5], s[6]], linear_velocity: [s[7], s[8], s[9]], angular_velocity: [s[10], s[11], s[12]], sleeping: !gw.world.is_active(id) }
    }

    pub fn remove(&self, gw: &mut GodotWorld, id: u32) {
        gw.remove(id);
    }
}

/// `SpectatorGroup.knock_launch_velocity`: `dir` (unit) tilted up by `lift_ratio`, at `speed * factor` clamped to `[speed_min, speed_max]`.
pub fn knock_launch_velocity(dir: [f32; 3], speed: f32, factor: f32, speed_min: f32, speed_max: f32, lift_ratio: f32) -> [f32; 3] {
    let launch = (speed * factor).clamp(speed_min, speed_max);
    let d = [dir[0], dir[1] + lift_ratio, dir[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    d.map(|c| c / len * launch)
}

/// `SpectatorGroup.knock_spin_scale`: 0 for a crawl up to 1 at full launch speed; multiply a random unit axis by `knock_spin` and this.
pub fn knock_spin_scale(speed: f32, factor: f32, speed_max: f32) -> f32 {
    (speed * factor / speed_max.max(0.001)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn ground(gw: &mut GodotWorld) {
        let flat = Shape::height_map_godot(&vec![0.0; 65 * 65], 65, 65).scaled([1.0, 1.0, 1.0]);
        gw.add_static(&flat, [0.0; 3], 1, 1);
    }

    #[test]
    fn capsule_falls_onto_a_height_field_and_rests() {
        let mut gw = GodotWorld::new();
        ground(&mut gw);
        let r = Ragdolls::new(RagdollSpec::new(0.3, 1.6, 65.0));
        let id = r.spawn(&mut gw, [0.0, 3.0, 0.0], [0.0; 3], [0.0; 3]);
        for _ in 0..300 {
            gw.step(DT);
        }
        let p = r.pose(&gw, id);
        assert!((p.pos[1] - r.body_y(0.0)).abs() < 0.05, "y {}", p.pos[1]);
        assert!(p.linear_velocity.iter().all(|v| v.abs() < 0.05), "{:?}", p.linear_velocity);
        r.remove(&mut gw, id);
    }

    #[test]
    fn a_car_speed_launch_throws_it_forward_and_up() {
        let mut gw = GodotWorld::new();
        ground(&mut gw);
        let r = Ragdolls::new(RagdollSpec::new(0.3, 1.6, 65.0));
        let car_speed = 25.0;
        let v = knock_launch_velocity([0.0, 0.0, -1.0], car_speed, 0.8, 1.0, 22.0, 0.3);
        let id = r.spawn(&mut gw, [0.0, r.body_y(0.0), 0.0], v, [0.0; 3]);
        let mut peak = 0.0f32;
        for _ in 0..30 {
            gw.step(DT);
            peak = peak.max(r.pose(&gw, id).pos[1]);
        }
        let p = r.pose(&gw, id);
        assert!(p.pos[2] < -8.0, "z {}", p.pos[2]);
        assert!(peak > r.body_y(0.0) + 0.5, "peak {peak}");
    }

    #[test]
    fn launch_velocity_is_clamped_and_tilted() {
        let v = knock_launch_velocity([0.0, 0.0, -1.0], 100.0, 0.8, 1.0, 22.0, 0.3);
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((len - 22.0).abs() < 1e-3 && v[1] > 0.0);
        assert_eq!(knock_spin_scale(0.0, 0.8, 22.0), 0.0);
    }
}

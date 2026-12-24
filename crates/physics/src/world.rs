//! The game's Jolt world: per-body damping and gravity-as-a-force run before each Jolt update, the stepping the car's tuning was made with.
use crate::{BodySpec, Motion, Shape, World};

#[derive(Clone, Copy, Debug)]
pub struct DynamicRules {
    pub linear_damp: f32,
    pub angular_damp: f32,
    pub gravity_scale: f32,
}

impl Default for DynamicRules {
    fn default() -> Self {
        DynamicRules { linear_damp: 0.0, angular_damp: 0.0, gravity_scale: 1.0 }
    }
}

pub struct GameWorld {
    pub world: World,
    pub gravity: [f32; 3],
    dynamics: Vec<(u32, DynamicRules)>,
    names: std::collections::HashMap<u32, String>,
}

impl GameWorld {
    pub fn new() -> GameWorld {
        GameWorld { world: World::for_game(), gravity: [0.0, -9.8, 0.0], dynamics: Vec::new(), names: Default::default() }
    }

    pub fn add_static(&mut self, shape: &Shape, pos: [f32; 3], layer: u32, mask: u32) -> u32 {
        let spec = BodySpec { layer, mask, ..BodySpec::default() };
        self.world.add_body_ex(shape, pos, [0.0, 0.0, 0.0, 1.0], Motion::Static, spec)
    }

    pub fn add_dynamic(&mut self, shape: &Shape, pos: [f32; 3], rot: [f32; 4], spec: BodySpec, rules: DynamicRules) -> u32 {
        let id = self.world.add_body_ex(shape, pos, rot, Motion::Dynamic, spec);
        self.dynamics.push((id, rules));
        id
    }

    pub fn set_name(&mut self, id: u32, name: &str) {
        self.names.insert(id, name.to_string());
    }

    pub fn name_of(&self, id: u32) -> &str {
        self.names.get(&id).map_or("", String::as_str)
    }

    pub fn remove(&mut self, id: u32) {
        self.names.remove(&id);
        self.dynamics.retain(|d| d.0 != id);
        self.world.remove_body(id);
    }

    pub fn pre_step(&mut self, dt: f32) {
        for &(id, r) in &self.dynamics {
            let lin = (1.0 - r.linear_damp * dt).max(0.0);
            let ang = (1.0 - r.angular_damp * dt).max(0.0);
            let mut inv_mass = 0.0f32;
            if unsafe { crate::sys::body_pre_step(self.world.raw(), id, lin, ang, &mut inv_mass) } == 0 {
                continue;
            }
            let g = self.gravity.map(|c| c * r.gravity_scale / inv_mass);
            self.world.add_force(id, g);
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.pre_step(dt);
        self.world.step(dt);
    }
}

impl Default for GameWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: [f32; 3] = [0.0, 0.0, 0.0];

    fn flat(n: u32, h: f32) -> Shape {
        Shape::height_map(&vec![h; (n * n) as usize], n, n).scaled([1.0, 1.0, 1.0])
    }

    #[test]
    fn box_rests_on_a_flat_height_map() {
        let mut w = GameWorld::new();
        let ground = flat(17, 2.0);
        w.add_static(&ground, REST, 1, 1);
        let cube = Shape::boxed([0.5; 3]);
        let id = w.add_dynamic(&cube, [0.0, 2.5, 0.0], [0.0, 0.0, 0.0, 1.0], BodySpec { mass: 100.0, ..BodySpec::default() }, DynamicRules::default());
        for _ in 0..180 {
            w.step(1.0 / 60.0);
        }
        let s = w.world.body_state(id);
        assert!((s[1] - 2.5).abs() < 0.05, "y {}", s[1]);
        assert!(s[7].abs() + s[8].abs() + s[9].abs() < 0.01);
    }

    #[test]
    fn a_box_over_the_edge_of_a_flat_height_map_far_from_zero_does_not_crash() {
        let mut w = GameWorld::new();
        let h = -62.7236;
        let ground = flat(17, h);
        w.add_static(&ground, REST, 1, 1);
        let cube = Shape::boxed([1.0; 3]);
        for at in [[8.0, h + 1.0, 0.0], [-8.0, h + 1.0, 0.0], [0.0, h + 1.0, 8.0], [0.0, h + 1.0, -8.0], [8.0, h + 1.0, 8.0]] {
            w.add_dynamic(&cube, at, [0.0, 0.0, 0.0, 1.0], BodySpec { mass: 100.0, ..BodySpec::default() }, DynamicRules::default());
        }
        for _ in 0..60 {
            w.step(1.0 / 60.0);
        }
    }

    #[test]
    fn ray_down_hits_the_sample_height_and_respects_mask_and_exclude() {
        let mut w = GameWorld::new();
        let ground = flat(17, 3.0);
        let id = w.add_static(&ground, REST, 2, 2);
        let hit = w.world.cast_ray([1.0, 10.0, 1.0], [1.0, -10.0, 1.0], 2, None).expect("hit");
        assert!((hit.point[1] - 3.0).abs() < 1e-4, "{:?}", hit.point);
        assert!((hit.normal[1] - 1.0).abs() < 1e-4, "{:?}", hit.normal);
        assert_eq!(hit.body, id);
        assert!(w.world.cast_ray([1.0, 10.0, 1.0], [1.0, -10.0, 1.0], 1, None).is_none());
        assert!(w.world.cast_ray([1.0, 10.0, 1.0], [1.0, -10.0, 1.0], 2, Some(id)).is_none());
    }

    #[test]
    fn free_fall_is_gravity_with_damping_applied_first() {
        let mut w = GameWorld::new();
        let cube = Shape::boxed([0.5; 3]);
        let rules = DynamicRules { linear_damp: 0.5, ..DynamicRules::default() };
        let id = w.add_dynamic(&cube, [0.0, 100.0, 0.0], [0.0, 0.0, 0.0, 1.0], BodySpec { mass: 10.0, ..BodySpec::default() }, rules);
        let dt = 1.0f32 / 60.0;
        let mut v = 0.0f32;
        for _ in 0..30 {
            w.step(dt);
            v = v * (1.0 - 0.5 * dt) - 9.8 * dt;
        }
        let s = w.world.body_state(id);
        assert!((s[8] - v).abs() < 1e-3, "{} vs {}", s[8], v);
    }

    #[test]
    fn mass_override_scales_inertia_and_com_offset_moves_the_centre() {
        let mut w = GameWorld::new();
        let cube = Shape::boxed([1.0, 0.5, 2.0]).with_center_of_mass([0.0, -0.3, 0.2]);
        let id = w.add_dynamic(&cube, [0.0, 5.0, 0.0], [0.0, 0.0, 0.0, 1.0], BodySpec { mass: 1200.0, ..BodySpec::default() }, DynamicRules::default());
        let m = w.world.mass_state(id);
        assert!((1.0 / m.inv_mass - 1200.0).abs() < 0.01);
        assert!((m.center_of_mass[1] - 4.7).abs() < 1e-5 && (m.center_of_mass[2] - 0.2).abs() < 1e-5, "{:?}", m.center_of_mass);
        assert!(m.inv_inertia_local.iter().all(|v| v.is_finite() && *v > 0.0));
    }

    #[test]
    fn a_dropped_box_reports_a_contact() {
        let mut w = GameWorld::new();
        let ground = flat(17, 0.0);
        let g = w.add_static(&ground, REST, 1, 1);
        let cube = Shape::boxed([0.5; 3]);
        let spec = BodySpec { reports_contacts: true, mass: 50.0, ..BodySpec::default() };
        w.add_dynamic(&cube, [0.0, 0.52, 0.0], [0.0, 0.0, 0.0, 1.0], spec, DynamicRules::default());
        w.step(1.0 / 60.0);
        let c = w.world.contacts();
        assert!(!c.is_empty() && c.iter().all(|c| c.a == g || c.b == g));
    }

    #[test]
    fn a_landing_box_reports_an_impulse_that_pushes_it_up() {
        let mut w = GameWorld::new();
        let g = w.add_static(&flat(17, 0.0), REST, 1, 1);
        let cube = Shape::boxed([0.5; 3]);
        let spec = BodySpec { reports_contacts: true, mass: 50.0, ..BodySpec::default() };
        let id = w.add_dynamic(&cube, [0.0, 0.52, 0.0], [0.0, 0.0, 0.0, 1.0], spec, DynamicRules::default());
        w.world.set_body_state(id, [0.0, 0.52, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, -5.0, 0.0], [0.0; 3]);
        w.step(1.0 / 60.0);
        let pts = w.world.contact_points();
        assert!(!pts.is_empty());
        let up: f32 = pts
            .iter()
            .map(|p| {
                assert!(p.a == g || p.b == g);
                if p.b == id { p.impulse_on_b[1] } else { -p.impulse_on_b[1] }
            })
            .sum();
        assert!(up > 50.0, "impulse on the box {up}");
    }

    #[test]
    fn only_bodies_that_ask_for_contacts_get_them_recorded() {
        let mut w = GameWorld::new();
        w.add_static(&flat(17, 0.0), REST, 1, 1);
        let cube = Shape::boxed([0.5; 3]);
        let spec = BodySpec { mass: 50.0, ..BodySpec::default() };
        let quiet = w.add_dynamic(&cube, [-3.0, 0.52, 0.0], [0.0, 0.0, 0.0, 1.0], spec, DynamicRules::default());
        let reporting = w.add_dynamic(&cube, [3.0, 0.52, 0.0], [0.0, 0.0, 0.0, 1.0], BodySpec { reports_contacts: true, ..spec }, DynamicRules::default());
        for _ in 0..30 {
            w.step(1.0 / 60.0);
        }
        assert!((w.world.body_state(quiet)[1] - 0.5).abs() < 0.05, "the quiet box still lands");
        let (contacts, points) = (w.world.contacts(), w.world.contact_points());
        assert!(!contacts.is_empty() && contacts.iter().all(|c| c.a == reporting || c.b == reporting), "{contacts:?}");
        assert!(!points.is_empty() && points.iter().all(|p| p.a == reporting || p.b == reporting), "{points:?}");
    }
}

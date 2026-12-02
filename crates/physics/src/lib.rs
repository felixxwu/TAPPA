//! Safe Rust wrapper over our Jolt shim (the physics engine Godot's project uses), plus the R1 spike scene.
pub mod bushes;
pub mod car;
pub mod contacts;
pub mod damage;
pub mod ragdoll;
pub mod restore;
pub mod spike;
pub mod statics;
pub mod static_world;
pub mod sys;
pub mod testing;
pub mod tree_fall;
pub mod vehicle;
pub mod world;
#[cfg(target_arch = "wasm32")]
mod wasm_stubs;

pub struct World(*mut sys::World);

pub struct Shape(*mut sys::Shape);
// A shape is an immutable Jolt object nobody else holds, so one built on a worker may move to the main thread.
unsafe impl Send for Shape {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Motion {
    Static = 0,
    Kinematic = 1,
    Dynamic = 2,
}

impl World {
    pub fn new(max_bodies: u32) -> World {
        World(unsafe { sys::world_new(max_bodies) })
    }
    pub fn step(&mut self, dt: f32) {
        unsafe { sys::world_step(self.0, dt) }
    }
    pub fn add_body(&mut self, shape: &Shape, pos: [f32; 3], rot: [f32; 4], motion: Motion) -> u32 {
        unsafe { sys::body_add(self.0, shape.0, pos.as_ptr(), rot.as_ptr(), motion as u32) }
    }
    /// Set up like Godot 4.6.3's `JoltSpace3D`: its default simulation settings, no Jolt gravity.
    pub fn new_godot() -> World {
        World(unsafe { sys::world_new_godot() })
    }
    /// Layers and masks are Godot's collision bits; `mass <= 0` keeps the shape's own mass.
    pub fn add_body_ex(&mut self, shape: &Shape, pos: [f32; 3], rot: [f32; 4], motion: Motion, spec: BodySpec) -> u32 {
        unsafe { sys::body_add_ex(self.0, shape.0, pos.as_ptr(), rot.as_ptr(), motion as u32, spec.layer, spec.mask, spec.mass, spec.flags()) }
    }
    pub fn set_body_shape(&mut self, id: u32, shape: &Shape) {
        unsafe { sys::body_set_shape(self.0, id, shape.0) }
    }
    /// Makes a dynamic body weigh `mass` as `base`, plus point masses `[x, y, z, kg]` in its own frame.
    pub fn set_body_load(&mut self, id: u32, base: &Shape, mass: f32, spots: &[[f32; 4]]) {
        unsafe { sys::body_set_load(self.0, id, base.0, mass, spots.as_ptr().cast(), spots.len() as u32) }
    }
    pub fn remove_body(&mut self, id: u32) {
        unsafe { sys::body_remove(self.0, id) }
    }
    /// `pos` is the body origin (Godot's `global_position`), not its centre of mass.
    pub fn set_body_state(&mut self, id: u32, pos: [f32; 3], rot: [f32; 4], lin: [f32; 3], ang: [f32; 3]) {
        unsafe { sys::body_set_state(self.0, id, pos.as_ptr(), rot.as_ptr(), lin.as_ptr(), ang.as_ptr()) }
    }
    /// Ragdoll bodies (layer `1 << 4`) pass through `id`, like the collision exception Godot gives each ragdoll with the car.
    pub fn ragdolls_ignore(&mut self, id: u32) {
        unsafe { sys::world_ragdoll_skip(self.0, id) }
    }
    pub fn is_active(&self, id: u32) -> bool {
        unsafe { sys::body_is_active(self.0, id) != 0 }
    }
    pub fn set_active(&mut self, id: u32, active: bool) {
        unsafe { sys::body_set_active(self.0, id, active as u32) }
    }
    pub fn add_force(&mut self, id: u32, f: [f32; 3]) {
        unsafe { sys::body_add_force(self.0, id, f.as_ptr()) }
    }
    /// `offset` is relative to the body origin, as in Godot's `apply_force(force, position)`.
    pub fn add_force_at(&mut self, id: u32, f: [f32; 3], offset: [f32; 3]) {
        let point = self.origin_plus(id, offset);
        unsafe { sys::body_add_force_at(self.0, id, f.as_ptr(), point.as_ptr()) }
    }
    pub fn add_torque(&mut self, id: u32, t: [f32; 3]) {
        unsafe { sys::body_add_torque(self.0, id, t.as_ptr()) }
    }
    pub fn add_impulse(&mut self, id: u32, i: [f32; 3]) {
        unsafe { sys::body_add_impulse(self.0, id, i.as_ptr()) }
    }
    /// `offset` is relative to the body origin, as in Godot's `apply_impulse(impulse, position)`.
    pub fn add_impulse_at(&mut self, id: u32, i: [f32; 3], offset: [f32; 3]) {
        let point = self.origin_plus(id, offset);
        unsafe { sys::body_add_impulse_at(self.0, id, i.as_ptr(), point.as_ptr()) }
    }
    pub fn add_torque_impulse(&mut self, id: u32, i: [f32; 3]) {
        unsafe { sys::body_add_torque_impulse(self.0, id, i.as_ptr()) }
    }
    pub fn mass_state(&self, id: u32) -> MassState {
        let mut o = [0.0f32; 16];
        unsafe { sys::body_mass_state(self.0, id, o.as_mut_ptr()) };
        MassState {
            inv_inertia_local: [o[0], o[1], o[2]],
            inv_inertia_world: [[o[3], o[4], o[5]], [o[6], o[7], o[8]], [o[9], o[10], o[11]]],
            inv_mass: o[12],
            center_of_mass: [o[13], o[14], o[15]],
        }
    }
    /// Closest hit along `from -> to` among bodies whose layer shares a bit with `mask`; back faces count.
    pub fn cast_ray(&self, from: [f32; 3], to: [f32; 3], mask: u32, exclude: Option<u32>) -> Option<RayHit> {
        let mut o = [0.0f32; 7];
        let mut body = 0u32;
        let hit = unsafe { sys::cast_ray(self.0, from.as_ptr(), to.as_ptr(), mask, exclude.unwrap_or(u32::MAX), o.as_mut_ptr(), &mut body) };
        (hit != 0).then(|| RayHit { point: [o[0], o[1], o[2]], normal: [o[3], o[4], o[5]], fraction: o[6], body })
    }
    /// Contacts the last `step` found, in Jolt's report order.
    pub fn contacts(&self) -> Vec<Contact> {
        (0..unsafe { sys::contact_count(self.0) })
            .map(|i| {
                let mut o = [0.0f32; 7];
                let mut ids = [0u32; 4];
                unsafe { sys::contact_get(self.0, i, o.as_mut_ptr(), ids.as_mut_ptr()) };
                Contact { a: ids[0], b: ids[1], sub_a: ids[2], sub_b: ids[3], point: [o[0], o[1], o[2]], normal: [o[3], o[4], o[5]], depth: o[6] }
            })
            .collect()
    }
    /// Every manifold point of the last `step`, with Godot's impulse estimate (what `get_contact_impulse` reports).
    pub fn contact_points(&self) -> Vec<ContactPoint> {
        (0..unsafe { sys::contact_point_count(self.0) })
            .map(|i| {
                let mut o = [0.0f32; 12];
                let mut ids = [0u32; 4];
                unsafe { sys::contact_point_get(self.0, i, o.as_mut_ptr(), ids.as_mut_ptr()) };
                ContactPoint { a: ids[0], b: ids[1], sub_a: ids[2], sub_b: ids[3], point_a: [o[0], o[1], o[2]], point_b: [o[3], o[4], o[5]], impulse_on_b: [o[6], o[7], o[8]], normal: [o[9], o[10], o[11]] }
            })
            .collect()
    }
    pub(crate) fn raw(&self) -> *mut sys::World {
        self.0
    }
    fn origin_plus(&self, id: u32, offset: [f32; 3]) -> [f32; 3] {
        let s = self.body_state(id);
        [s[0] + offset[0], s[1] + offset[1], s[2] + offset[2]]
    }
    /// Position(3), rotation xyzw(4), linear velocity(3), angular velocity(3).
    pub fn body_state(&self, id: u32) -> [f32; 13] {
        let mut out = [0.0f32; 13];
        unsafe { sys::body_state(self.0, id, out.as_mut_ptr()) };
        out
    }
}

/// One box of a compound shape.
#[derive(Clone, Copy, Debug)]
pub struct BoxPart {
    pub half: [f32; 3],
    pub radius: f32,
    pub center: [f32; 3],
    pub rot: [f32; 4],
    pub id: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct BodySpec {
    pub layer: u32,
    pub mask: u32,
    pub mass: f32,
    pub allow_sleeping: bool,
    pub linear_cast: bool,
    pub reports_contacts: bool,
}

impl Default for BodySpec {
    fn default() -> Self {
        BodySpec { layer: 1, mask: 1, mass: 0.0, allow_sleeping: true, linear_cast: false, reports_contacts: false }
    }
}

impl BodySpec {
    fn flags(&self) -> u32 {
        self.allow_sleeping as u32 | (self.linear_cast as u32) << 1 | (self.reports_contacts as u32) << 2
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MassState {
    pub inv_inertia_local: [f32; 3],
    pub inv_inertia_world: [[f32; 3]; 3],
    pub inv_mass: f32,
    pub center_of_mass: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub fraction: f32,
    pub body: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub a: u32,
    pub b: u32,
    /// The user data of the sub shape each body touched: a felled-tree box's tree index, 0 for plain shapes.
    pub sub_a: u32,
    pub sub_b: u32,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub depth: f32,
}

/// One point of a contact manifold. The impulse acts on body `b`; body `a` feels the negative.
#[derive(Clone, Copy, Debug)]
pub struct ContactPoint {
    pub a: u32,
    pub b: u32,
    pub sub_a: u32,
    pub sub_b: u32,
    pub point_a: [f32; 3],
    pub point_b: [f32; 3],
    pub impulse_on_b: [f32; 3],
    /// World-space normal pointing from `a` toward `b`.
    pub normal: [f32; 3],
}

impl Drop for World {
    fn drop(&mut self) {
        unsafe { sys::world_free(self.0) }
    }
}

impl Shape {
    pub fn boxed(half_extents: [f32; 3]) -> Shape {
        Shape(unsafe { sys::shape_box(half_extents.as_ptr()) })
    }
    /// Godot's `CapsuleShape3D`: `height` is the full length including both caps.
    pub fn capsule(radius: f32, height: f32) -> Shape {
        Shape(unsafe { sys::shape_capsule(radius, height) })
    }
    /// A box with an explicit convex radius (Godot shrinks it for thin boxes).
    pub fn boxed_r(half_extents: [f32; 3], radius: f32) -> Shape {
        Shape(unsafe { sys::shape_box_r(half_extents.as_ptr(), radius) })
    }
    /// The convex hull of `points`, like Godot's `ConvexPolygonShape3D`.
    pub fn convex_hull(points: &[[f32; 3]], radius: f32) -> Shape {
        let flat: Vec<f32> = points.iter().flatten().copied().collect();
        let p = unsafe { sys::shape_convex_hull(flat.as_ptr(), points.len() as u32, radius) };
        assert!(!p.is_null(), "Jolt rejected the hull");
        Shape(p)
    }
    /// A concave triangle mesh, like Godot's `ConcavePolygonShape3D`; `tris` is three points per triangle, `None` with no triangles.
    pub fn triangle_mesh(tris: &[[f32; 3]]) -> Option<Shape> {
        if tris.len() < 3 {
            return None;
        }
        let flat: Vec<f32> = tris.iter().flatten().copied().collect();
        let p = unsafe { sys::shape_triangle_mesh(flat.as_ptr(), (tris.len() / 3) as u32) };
        assert!(!p.is_null(), "Jolt rejected the mesh");
        Some(Shape(p))
    }
    /// Boxes placed in one body; each reports its `id` in contacts. Needs at least one.
    pub fn compound_boxes(boxes: &[BoxPart]) -> Shape {
        let half: Vec<f32> = boxes.iter().flat_map(|b| b.half).collect();
        let radii: Vec<f32> = boxes.iter().map(|b| b.radius).collect();
        let centers: Vec<f32> = boxes.iter().flat_map(|b| b.center).collect();
        let rots: Vec<f32> = boxes.iter().flat_map(|b| b.rot).collect();
        let ids: Vec<u32> = boxes.iter().map(|b| b.id).collect();
        let p = unsafe { sys::shape_compound_boxes(half.as_ptr(), radii.as_ptr(), centers.as_ptr(), rots.as_ptr(), ids.as_ptr(), ids.len() as u32) };
        assert!(!p.is_null(), "Jolt rejected the compound");
        Shape(p)
    }
    /// `n * n` samples, row-major; point (x, y) is `offset + scale * (x, samples[y * n + x], y)`.
    pub fn heightfield(samples: &[f32], n: u32, scale: [f32; 3], offset: [f32; 3]) -> Shape {
        assert_eq!(samples.len(), (n * n) as usize);
        let p = unsafe { sys::shape_heightfield(samples.as_ptr(), n, scale.as_ptr(), offset.as_ptr()) };
        assert!(!p.is_null(), "Jolt rejected the heightfield");
        Shape(p)
    }
}

impl Shape {
    /// Godot's `JoltHeightMapShape3D`: `width * depth` samples, row-major, unit cells centred on the origin.
    pub fn height_map_godot(samples: &[f32], width: u32, depth: u32) -> Shape {
        assert_eq!(samples.len(), (width * depth) as usize);
        let p = unsafe { sys::shape_height_map_godot(samples.as_ptr(), width, depth) };
        assert!(!p.is_null(), "Jolt rejected the height map");
        Shape(p)
    }
    pub fn scaled(&self, scale: [f32; 3]) -> Shape {
        let p = unsafe { sys::shape_scaled(self.0, scale.as_ptr()) };
        assert!(!p.is_null(), "Jolt rejected the scale");
        Shape(p)
    }
    /// Puts the centre of mass at `com` in this shape's frame.
    pub fn with_center_of_mass(&self, com: [f32; 3]) -> Shape {
        let p = unsafe { sys::shape_with_com(self.0, com.as_ptr()) };
        assert!(!p.is_null());
        Shape(p)
    }
    pub fn transformed(&self, pos: [f32; 3], rot: [f32; 4]) -> Shape {
        let p = unsafe { sys::shape_transformed(self.0, pos.as_ptr(), rot.as_ptr()) };
        assert!(!p.is_null());
        Shape(p)
    }
}

impl Drop for Shape {
    fn drop(&mut self) {
        unsafe { sys::shape_free(self.0) }
    }
}

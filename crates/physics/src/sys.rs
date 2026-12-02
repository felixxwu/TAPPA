//! Raw bindings to `cpp/shim.h`, plus the Rust allocator that Jolt's memory goes through.
use std::alloc::{alloc, dealloc, Layout};

#[repr(C)]
pub struct World {
    _p: [u8; 0],
}
#[repr(C)]
pub struct Shape {
    _p: [u8; 0],
}

extern "C" {
    pub fn world_new(max_bodies: u32) -> *mut World;
    pub fn world_free(w: *mut World);
    pub fn world_step(w: *mut World, dt: f32);
    pub fn shape_box(half_extents: *const f32) -> *mut Shape;
    pub fn shape_heightfield(samples: *const f32, n: u32, scale: *const f32, offset: *const f32) -> *mut Shape;
    pub fn shape_free(s: *mut Shape);
    pub fn body_add(w: *mut World, s: *const Shape, pos: *const f32, rot: *const f32, motion: u32) -> u32;
    pub fn body_state(w: *mut World, id: u32, out: *mut f32);

    pub fn world_new_godot() -> *mut World;
    pub fn body_pre_step(w: *mut World, id: u32, linear_factor: f32, angular_factor: f32, inv_mass_out: *mut f32) -> u32;
    pub fn shape_height_map_godot(samples: *const f32, width: u32, depth: u32) -> *mut Shape;
    pub fn shape_scaled(inner: *const Shape, scale: *const f32) -> *mut Shape;
    pub fn shape_with_com(inner: *const Shape, com: *const f32) -> *mut Shape;
    pub fn shape_transformed(inner: *const Shape, pos: *const f32, rot: *const f32) -> *mut Shape;
    pub fn body_add_ex(w: *mut World, s: *const Shape, pos: *const f32, rot: *const f32, motion: u32, layer: u32, mask: u32, mass: f32, flags: u32) -> u32;
    pub fn body_remove(w: *mut World, id: u32);
    pub fn world_ragdoll_skip(w: *mut World, id: u32);
    pub fn body_set_state(w: *mut World, id: u32, pos: *const f32, rot: *const f32, lin: *const f32, ang: *const f32);
    pub fn body_is_active(w: *mut World, id: u32) -> u32;
    pub fn body_set_active(w: *mut World, id: u32, active: u32);
    pub fn body_add_force(w: *mut World, id: u32, f: *const f32);
    pub fn body_add_force_at(w: *mut World, id: u32, f: *const f32, point: *const f32);
    pub fn body_add_torque(w: *mut World, id: u32, t: *const f32);
    pub fn body_add_impulse(w: *mut World, id: u32, i: *const f32);
    pub fn body_add_impulse_at(w: *mut World, id: u32, i: *const f32, point: *const f32);
    pub fn body_add_torque_impulse(w: *mut World, id: u32, i: *const f32);
    pub fn body_mass_state(w: *mut World, id: u32, out: *mut f32);
    pub fn cast_ray(w: *mut World, from: *const f32, to: *const f32, mask: u32, exclude: u32, out: *mut f32, body_out: *mut u32) -> u32;
    pub fn contact_count(w: *mut World) -> u32;
    pub fn contact_get(w: *mut World, i: u32, out: *mut f32, ids: *mut u32);
    pub fn contact_point_count(w: *mut World) -> u32;
    pub fn contact_point_get(w: *mut World, i: u32, out: *mut f32, ids: *mut u32);
    pub fn shape_capsule(radius: f32, height: f32) -> *mut Shape;
    pub fn shape_box_r(half: *const f32, radius: f32) -> *mut Shape;
    pub fn shape_triangle_mesh(tris: *const f32, n_tris: u32) -> *mut Shape;
    pub fn shape_convex_hull(points: *const f32, n: u32, radius: f32) -> *mut Shape;
    pub fn shape_compound_boxes(half: *const f32, radii: *const f32, centers: *const f32, rots: *const f32, ids: *const u32, n: u32) -> *mut Shape;
    pub fn body_set_shape(w: *mut World, id: u32, s: *const Shape);
    pub fn body_set_load(w: *mut World, id: u32, base: *const Shape, mass: f32, spots: *const f32, n: u32);
}

// Each block is preceded by a 16-byte header holding (total size, alignment) so free needs no layout.
const HEADER: usize = 16;

#[no_mangle]
pub unsafe extern "C" fn tappa_alloc(size: usize, align: usize) -> *mut u8 {
    let align = align.max(HEADER);
    let total = size + align;
    let base = alloc(Layout::from_size_align_unchecked(total, align));
    if base.is_null() {
        return base;
    }
    let p = base.add(align);
    let h = p.sub(HEADER) as *mut usize;
    h.write(total);
    h.add(1).write(align);
    p
}

#[no_mangle]
pub unsafe extern "C" fn tappa_free(p: *mut u8) {
    if p.is_null() {
        return;
    }
    let h = p.sub(HEADER) as *const usize;
    let (total, align) = (h.read(), h.add(1).read());
    dealloc(p.sub(align), Layout::from_size_align_unchecked(total, align));
}

#[no_mangle]
pub unsafe extern "C" fn tappa_realloc(p: *mut u8, old_size: usize, new_size: usize) -> *mut u8 {
    let n = tappa_alloc(new_size, HEADER);
    if !n.is_null() && !p.is_null() {
        std::ptr::copy_nonoverlapping(p, n, old_size.min(new_size));
    }
    tappa_free(p);
    n
}

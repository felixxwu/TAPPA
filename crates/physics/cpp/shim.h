// Flat C surface over Jolt for the Rust side. Handles are opaque; all vectors are plain float arrays.
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct TappaWorld TappaWorld;
typedef struct TappaShape TappaShape;

// Provided by Rust: one global allocator owns all of Jolt's memory.
void *tappa_alloc(size_t size, size_t align);
void *tappa_realloc(void *ptr, size_t old_size, size_t new_size);
void tappa_free(void *ptr);

TappaWorld *world_new(uint32_t max_bodies);
void world_free(TappaWorld *w);
void world_step(TappaWorld *w, float dt);

TappaShape *shape_box(const float half_extents[3]);
// n*n samples, row-major; point (x, y) is offset + scale * (x, samples[y*n+x], y).
TappaShape *shape_heightfield(const float *samples, uint32_t n, const float scale[3], const float offset[3]);
void shape_free(TappaShape *s);

// motion: 0 static, 1 kinematic, 2 dynamic. rot is a quaternion (x, y, z, w). Returns the body id.
uint32_t body_add(TappaWorld *w, const TappaShape *s, const float pos[3], const float rot[4], uint32_t motion);
// out = position(3), rotation xyzw(4), linear velocity(3), angular velocity(3).
void body_state(TappaWorld *w, uint32_t id, float out[13]);

// A world set up like Godot 4.6.3's JoltSpace3D (project defaults, zero Jolt gravity, 64 MB temp buffer).
TappaWorld *world_new_godot(void);
// Applies Godot's JoltBody3D::_integrate_forces damping to an active body. Returns 0 if the body is asleep.
uint32_t body_pre_step(TappaWorld *w, uint32_t id, float linear_factor, float angular_factor, float *inv_mass_out);

// Godot's JoltHeightMapShape3D::_build: width*depth samples, row-major, unit cells centred on the origin.
TappaShape *shape_height_map_godot(const float *samples, uint32_t width, uint32_t depth);
TappaShape *shape_scaled(const TappaShape *inner, const float scale[3]);
// Makes the body's centre of mass `com` in the inner shape's frame (JoltShape3D::with_center_of_mass).
TappaShape *shape_with_com(const TappaShape *inner, const float com[3]);
TappaShape *shape_transformed(const TappaShape *inner, const float pos[3], const float rot[4]);

TappaShape *shape_box_r(const float half[3], float radius);
TappaShape *shape_triangle_mesh(const float *tris, uint32_t n_tris);
TappaShape *shape_convex_hull(const float *points, uint32_t n, float radius);
TappaShape *shape_compound_boxes(const float *half, const float *radii, const float *centers, const float *rots, const uint32_t *ids, uint32_t n);
void body_set_shape(TappaWorld *w, uint32_t id, const TappaShape *s);
// Makes the dynamic body `base` at `mass` plus n point masses: spots is n * (x, y, z, kg) in the body's frame.
void body_set_load(TappaWorld *w, uint32_t id, const TappaShape *base, float mass, const float *spots, uint32_t n);

// flags: 1 allow sleeping, 2 linear cast (CCD), 4 reports contacts. mass <= 0 keeps the shape's own mass.
uint32_t body_add_ex(TappaWorld *w, const TappaShape *s, const float pos[3], const float rot[4], uint32_t motion, uint32_t layer, uint32_t mask, float mass, uint32_t flags);
void body_remove(TappaWorld *w, uint32_t id);
// pos(3) is the body origin, not the centre of mass.
void world_ragdoll_skip(TappaWorld *w, uint32_t id);
void body_set_state(TappaWorld *w, uint32_t id, const float pos[3], const float rot[4], const float lin[3], const float ang[3]);
uint32_t body_is_active(TappaWorld *w, uint32_t id);
void body_set_active(TappaWorld *w, uint32_t id, uint32_t active);
void body_add_force(TappaWorld *w, uint32_t id, const float f[3]);
void body_add_force_at(TappaWorld *w, uint32_t id, const float f[3], const float point[3]);
void body_add_torque(TappaWorld *w, uint32_t id, const float t[3]);
void body_add_impulse(TappaWorld *w, uint32_t id, const float i[3]);
void body_add_impulse_at(TappaWorld *w, uint32_t id, const float i[3], const float point[3]);
void body_add_torque_impulse(TappaWorld *w, uint32_t id, const float i[3]);
// out = local-space inverse inertia diagonal(3), world-space inverse inertia 3x3 row-major(9), inverse mass(1), centre of mass position(3).
void body_mass_state(TappaWorld *w, uint32_t id, float out[16]);

// Closest hit, Godot's intersect_ray settings (back faces hit, convex shapes hollow). Bodies whose layer
// shares a bit with `mask` are hit; `exclude` is a body id or 0xFFFFFFFF. out = point(3), normal(3), fraction(1).
uint32_t cast_ray(TappaWorld *w, const float from[3], const float to[3], uint32_t mask, uint32_t exclude, float out[7], uint32_t *body_out);

// Contacts reported by the last world_step (cleared at the next one). out = point on a(3), normal a->b(3), penetration depth(1).
uint32_t contact_count(TappaWorld *w);
// ids = body a, body b, then the user data of the sub shape each touched (a compound box reports its own id; others 0).
void contact_get(TappaWorld *w, uint32_t i, float out[7], uint32_t ids[4]);

// Manifold points of the last step with Godot's contact impulse estimate. out = point on a(3), point on b(3), impulse on b(3) (a gets the negative), normal a->b(3).
uint32_t contact_point_count(TappaWorld *w);
void contact_point_get(TappaWorld *w, uint32_t i, float out[12], uint32_t ids[4]);
// Godot's CapsuleShape3D: `height` is the full length including both caps.
TappaShape *shape_capsule(float radius, float height);

#ifdef __cplusplus
}
#endif

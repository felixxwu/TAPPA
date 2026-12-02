#include <Jolt/Jolt.h>
#include <Jolt/Core/Factory.h>
#include <Jolt/Core/JobSystemSingleThreaded.h>
#include <Jolt/Core/TempAllocator.h>
#include <Jolt/Physics/Body/BodyCreationSettings.h>
#include <Jolt/Physics/Body/BodyLock.h>
#include <Jolt/Physics/Body/BodyFilter.h>
#include <Jolt/Physics/Collision/CastResult.h>
#include <Jolt/Physics/Collision/CollisionCollectorImpl.h>
#include <Jolt/Physics/Collision/ContactListener.h>
#include <Jolt/Physics/Collision/EstimateCollisionResponse.h>
#include <Jolt/Physics/Collision/Shape/CapsuleShape.h>
#include <Jolt/Physics/Collision/RayCast.h>
#include <Jolt/Physics/Collision/Shape/BoxShape.h>
#include <Jolt/Physics/Collision/Shape/ConvexHullShape.h>
#include <Jolt/Physics/Collision/Shape/StaticCompoundShape.h>
#include <Jolt/Physics/Collision/Shape/HeightFieldShape.h>
#include <Jolt/Physics/Collision/Shape/MeshShape.h>
#include <Jolt/Physics/Collision/Shape/OffsetCenterOfMassShape.h>
#include <Jolt/Physics/Collision/Shape/RotatedTranslatedShape.h>
#include <Jolt/Physics/Collision/Shape/ScaledShape.h>
#include <Jolt/Physics/PhysicsSettings.h>
#include <Jolt/Physics/PhysicsSystem.h>
#include <Jolt/RegisterTypes.h>

#include <math.h>

#include <mutex>
#include <vector>

#include "shim.h"

using namespace JPH;

namespace {

constexpr ObjectLayer kStatic = 0;
constexpr ObjectLayer kMoving = 1;

class BPLayers final : public BroadPhaseLayerInterface {
public:
	uint GetNumBroadPhaseLayers() const override { return 2; }
	BroadPhaseLayer GetBroadPhaseLayer(ObjectLayer l) const override { return BroadPhaseLayer(uint8(l)); }
#if defined(JPH_EXTERNAL_PROFILE) || defined(JPH_PROFILE_ENABLED)
	const char *GetBroadPhaseLayerName(BroadPhaseLayer) const override { return "layer"; }
#endif
};

class ObjVsBP final : public ObjectVsBroadPhaseLayerFilter {
public:
	bool ShouldCollide(ObjectLayer l, BroadPhaseLayer bp) const override { return l == kMoving || bp == BroadPhaseLayer(uint8(kMoving)); }
};

class ObjPair final : public ObjectLayerPairFilter {
public:
	bool ShouldCollide(ObjectLayer a, ObjectLayer b) const override { return a == kMoving || b == kMoving; }
};

struct Contact {
	uint32 a, b;
	uint32 sub_a, sub_b;
	float v[7];
};

// One manifold point as Godot's contact listener reports it: both world points and the impulse on body b (a gets the negative).
struct ContactPoint {
	uint32 a, b;
	uint32 sub_a, sub_b;
	float v[12];
};

uint32 layer_of(const Body &b) { return (uint32)(b.GetUserData() & 0xFFFFFFFFu); }
uint32 mask_of(const Body &b) { return (uint32)(b.GetUserData() >> 32); }

class Contacts final : public ContactListener {
public:
	std::vector<Contact> list;
	std::vector<ContactPoint> points;
	uint32_t ragdoll_skip = 0xFFFFFFFFu;

	ValidateResult OnContactValidate(const Body &a, const Body &b, RVec3Arg, const CollideShapeResult &) override {
		if (ragdoll_skip != 0xFFFFFFFFu) {
			bool a_rag = (layer_of(a) & 16u) != 0, b_rag = (layer_of(b) & 16u) != 0;
			if ((a_rag && b.GetID().GetIndexAndSequenceNumber() == ragdoll_skip) || (b_rag && a.GetID().GetIndexAndSequenceNumber() == ragdoll_skip)) {
				return ValidateResult::RejectAllContactsForThisBodyPair;
			}
		}
		bool hit = (layer_of(a) & mask_of(b)) != 0 || (layer_of(b) & mask_of(a)) != 0;
		return hit ? ValidateResult::AcceptAllContactsForThisBodyPair : ValidateResult::RejectAllContactsForThisBodyPair;
	}
	void OnContactAdded(const Body &a, const Body &b, const ContactManifold &m, ContactSettings &s) override { push(a, b, m, s); }
	void OnContactPersisted(const Body &a, const Body &b, const ContactManifold &m, ContactSettings &s) override { push(a, b, m, s); }

private:
	void push(const Body &a, const Body &b, const ContactManifold &m, const ContactSettings &s) {
		// Godot's JoltContactListener3D::_try_add_contacts: the solver's estimate of each point's impulse.
		CollisionEstimationResult est;
		EstimateCollisionResponse(a, b, m, est, s.mCombinedFriction, s.mCombinedRestitution, 1.0f, 5);
		for (uint i = 0; i < m.mRelativeContactPointsOn1.size(); i++) {
			ContactPoint cp;
			cp.a = a.GetID().GetIndexAndSequenceNumber();
			cp.b = b.GetID().GetIndexAndSequenceNumber();
			cp.sub_a = (uint32)a.GetShape()->GetSubShapeUserData(m.mSubShapeID1);
			cp.sub_b = (uint32)b.GetShape()->GetSubShapeUserData(m.mSubShapeID2);
			RVec3 p1 = m.mBaseOffset + m.mRelativeContactPointsOn1[i];
			RVec3 p2 = m.mBaseOffset + m.mRelativeContactPointsOn2[i];
			const CollisionEstimationResult::Impulse &im = est.mImpulses[i];
			Vec3 imp = m.mWorldSpaceNormal * im.mContactImpulse + est.mTangent1 * im.mFrictionImpulse1 + est.mTangent2 * im.mFrictionImpulse2;
			float v[12] = {(float)p1.GetX(), (float)p1.GetY(), (float)p1.GetZ(), (float)p2.GetX(), (float)p2.GetY(), (float)p2.GetZ(), imp.GetX(), imp.GetY(), imp.GetZ(), m.mWorldSpaceNormal.GetX(), m.mWorldSpaceNormal.GetY(), m.mWorldSpaceNormal.GetZ()};
			for (int k = 0; k < 12; k++) {
				cp.v[k] = v[k];
			}
			points.push_back(cp);
		}
		Contact c;
		c.a = a.GetID().GetIndexAndSequenceNumber();
		c.b = b.GetID().GetIndexAndSequenceNumber();
		c.sub_a = (uint32)a.GetShape()->GetSubShapeUserData(m.mSubShapeID1);
		c.sub_b = (uint32)b.GetShape()->GetSubShapeUserData(m.mSubShapeID2);
		RVec3 p = m.GetWorldSpaceContactPointOn1(0);
		float v[7] = {(float)p.GetX(), (float)p.GetY(), (float)p.GetZ(), m.mWorldSpaceNormal.GetX(), m.mWorldSpaceNormal.GetY(), m.mWorldSpaceNormal.GetZ(), m.mPenetrationDepth};
		for (int i = 0; i < 7; i++) {
			c.v[i] = v[i];
		}
		list.push_back(c);
	}
};

class RayBodyFilter final : public BodyFilter {
public:
	uint32 mask;
	BodyID exclude;
	bool ShouldCollide(const BodyID &id) const override { return id != exclude; }
	bool ShouldCollideLocked(const Body &b) const override { return (layer_of(b) & mask) != 0; }
};

void *alloc_fn(size_t size) { return tappa_alloc(size, 16); }
void *realloc_fn(void *p, size_t old_size, size_t new_size) { return tappa_realloc(p, old_size, new_size); }
void free_fn(void *p) { tappa_free(p); }
void *aligned_alloc_fn(size_t size, size_t align) { return tappa_alloc(size, align); }

void init_jolt() {
	static std::once_flag once;
	std::call_once(once, [] {
		JPH_IF_ENABLE_ASSERTS(AssertFailed = [](const char *e, const char *m, const char *f, uint l) { fprintf(stderr, "JPH assert %s (%s) %s:%u\n", e, m ? m : "", f, l); return true; };)
		Allocate = alloc_fn;
		Reallocate = realloc_fn;
		Free = free_fn;
		AlignedAllocate = aligned_alloc_fn;
		AlignedFree = free_fn;
		Factory::sInstance = new Factory();
		RegisterTypes();
	});
}

}

struct TappaWorld {
	BPLayers bp_layers;
	ObjVsBP obj_vs_bp;
	ObjPair obj_pair;
	// Same size as Godot's jolt_physics_3d/limits/temporary_memory_buffer_size (64 MB).
	TempAllocatorImpl temp{64u * 1024u * 1024u};
	JobSystemSingleThreaded jobs{cMaxPhysicsJobs};
	PhysicsSystem system;
	Contacts contacts;
};

extern "C" {

TappaWorld *world_new(uint32_t max_bodies) {
	init_jolt();
	TappaWorld *w = new TappaWorld();
	w->system.Init(max_bodies, 0, 65536, 10240, w->bp_layers, w->obj_vs_bp, w->obj_pair);
	return w;
}

void world_free(TappaWorld *w) { delete w; }

void world_step(TappaWorld *w, float dt) {
	w->contacts.list.clear();
	w->contacts.points.clear();
	w->system.Update(dt, 1, &w->temp, &w->jobs);
}

TappaShape *shape_box(const float h[3]) {
	init_jolt();
	const Shape *s = new BoxShape(Vec3(h[0], h[1], h[2]));
	s->AddRef();
	return (TappaShape *)s;
}

TappaShape *shape_heightfield(const float *samples, uint32_t n, const float scale[3], const float offset[3]) {
	init_jolt();
	HeightFieldShapeSettings settings(samples, Vec3(offset[0], offset[1], offset[2]), Vec3(scale[0], scale[1], scale[2]), n);
	ShapeSettings::ShapeResult r = settings.Create();
	if (r.HasError()) {
		return nullptr;
	}
	const Shape *s = r.Get().GetPtr();
	s->AddRef();
	return (TappaShape *)s;
}

void shape_free(TappaShape *s) { ((const Shape *)s)->Release(); }

uint32_t body_add(TappaWorld *w, const TappaShape *s, const float p[3], const float q[4], uint32_t motion) {
	EMotionType type = motion == 0 ? EMotionType::Static : motion == 1 ? EMotionType::Kinematic : EMotionType::Dynamic;
	BodyCreationSettings bcs((const Shape *)s, RVec3(p[0], p[1], p[2]), Quat(q[0], q[1], q[2], q[3]), type, motion == 0 ? kStatic : kMoving);
	BodyID id = w->system.GetBodyInterface().CreateAndAddBody(bcs, motion == 0 ? EActivation::DontActivate : EActivation::Activate);
	return id.GetIndexAndSequenceNumber();
}

void body_state(TappaWorld *w, uint32_t id, float out[13]) {
	BodyInterface &bi = w->system.GetBodyInterface();
	BodyID b(id);
	RVec3 p = bi.GetPosition(b);
	Quat q = bi.GetRotation(b);
	Vec3 lv = bi.GetLinearVelocity(b);
	Vec3 av = bi.GetAngularVelocity(b);
	float v[13] = {(float)p.GetX(), (float)p.GetY(), (float)p.GetZ(), q.GetX(), q.GetY(), q.GetZ(), q.GetW(), lv.GetX(), lv.GetY(), lv.GetZ(), av.GetX(), av.GetY(), av.GetZ()};
	for (int i = 0; i < 13; i++) {
		out[i] = v[i];
	}
}

}

namespace {

float deg_to_rad(float d) { return d * (float)(3.14159265358979323846 / 180.0); }

ShapeRefC godot_height_field(const float *samples, uint32 width, uint32 depth) {
	const float offset_x = (float)(-(int)(width - 1)) / 2.0f;
	const float offset_y = (float)(-(int)(depth - 1)) / 2.0f;
	std::vector<float> rev(width * depth);
	for (uint32 z = 0; z < depth; ++z) {
		uint32 z_rev = (depth - 1) - z;
		for (uint32 x = 0; x < width; ++x) {
			float h = samples[z * width + x];
			rev[z_rev * width + x] = h != h ? FLT_MAX : h;
		}
	}
	HeightFieldShapeSettings settings(rev.data(), Vec3(offset_x, 0, offset_y), Vec3::sReplicate(1.0f), width);
	settings.mBitsPerSample = settings.CalculateBitsPerSampleForError(0.0f);
	settings.mActiveEdgeCosThresholdAngle = cosf(deg_to_rad(50.0f));
	ShapeSettings::ShapeResult r = settings.Create();
	if (r.HasError()) {
		return nullptr;
	}
	ScaledShapeSettings scaled(r.Get(), Vec3(1, 1, -1));
	ShapeSettings::ShapeResult sr = scaled.Create();
	return sr.HasError() ? nullptr : sr.Get();
}

ShapeRefC godot_mesh(const float *samples, uint32 width, uint32 depth) {
	const int qx = (int)width - 1;
	const int qz = (int)depth - 1;
	const float offset_x = (float)(-qx) / 2.0f;
	const float offset_z = (float)(-qz) / 2.0f;
	VertexList vertices;
	vertices.reserve(width * depth);
	for (uint32 z = 0; z < depth; ++z) {
		for (uint32 x = 0; x < width; ++x) {
			vertices.emplace_back(offset_x + (float)x, samples[z * width + x], offset_z + (float)z);
		}
	}
	auto hole = [&](uint32 i) { float h = vertices[i].y; return h == FLT_MAX || h != h; };
	IndexedTriangleList indices;
	for (int z = 0; z < qz; ++z) {
		for (int x = 0; x < qx; ++x) {
			uint32 lr = z * width + x, ll = z * width + (x + 1), ur = (z + 1) * width + x, ul = (z + 1) * width + (x + 1);
			if (!(hole(lr) || hole(ur) || hole(ll))) {
				indices.emplace_back(lr, ur, ll);
			}
			if (!(hole(ll) || hole(ur) || hole(ul))) {
				indices.emplace_back(ll, ur, ul);
			}
		}
	}
	MeshShapeSettings settings(std::move(vertices), std::move(indices));
	settings.mActiveEdgeCosThresholdAngle = cosf(deg_to_rad(50.0f));
	ShapeSettings::ShapeResult r = settings.Create();
	return r.HasError() ? nullptr : r.Get();
}

TappaShape *own(ShapeRefC s) {
	if (s == nullptr) {
		return nullptr;
	}
	const Shape *p = s.GetPtr();
	p->AddRef();
	return (TappaShape *)p;
}

Vec3 v3(const float v[3]) { return Vec3(v[0], v[1], v[2]); }

}

extern "C" {

TappaWorld *world_new_godot(void) {
	init_jolt();
	TappaWorld *w = new TappaWorld();
	w->system.Init(10240, 0, 65536, 20480, w->bp_layers, w->obj_vs_bp, w->obj_pair);
	PhysicsSettings s;
	s.mBaumgarte = 0.2f;
	s.mSpeculativeContactDistance = 0.02f;
	s.mPenetrationSlop = 0.02f;
	s.mLinearCastThreshold = 0.75f;
	s.mLinearCastMaxPenetration = 0.25f;
	float cache_dist = 0.001f;
	s.mBodyPairCacheMaxDeltaPositionSq = cache_dist * cache_dist;
	s.mBodyPairCacheCosMaxDeltaRotationDiv2 = cosf(deg_to_rad(2.0f) / 2.0f);
	s.mNumVelocitySteps = 10;
	s.mNumPositionSteps = 2;
	s.mMinVelocityForRestitution = 1.0f;
	s.mTimeBeforeSleep = 0.5f;
	s.mPointVelocitySleepThreshold = 0.03f;
	s.mUseBodyPairContactCache = true;
	s.mAllowSleeping = true;
	w->system.SetPhysicsSettings(s);
	w->system.SetGravity(Vec3::sZero());
	w->system.SetContactListener(&w->contacts);
	return w;
}

uint32_t body_pre_step(TappaWorld *w, uint32_t id, float lin_f, float ang_f, float *inv_mass_out) {
	BodyLockWrite lock(w->system.GetBodyLockInterface(), BodyID(id));
	if (!lock.Succeeded() || !lock.GetBody().IsActive()) {
		return 0;
	}
	MotionProperties &mp = *lock.GetBody().GetMotionPropertiesUnchecked();
	mp.SetLinearVelocity(mp.GetLinearVelocity() * lin_f);
	mp.SetAngularVelocity(mp.GetAngularVelocity() * ang_f);
	*inv_mass_out = mp.GetInverseMass();
	return 1;
}

TappaShape *shape_height_map_godot(const float *samples, uint32_t width, uint32_t depth) {
	init_jolt();
	if (width < 2 || depth < 2) {
		return nullptr;
	}
	if (width != depth || width / 2 < 2) {
		return own(godot_mesh(samples, width, depth));
	}
	return own(godot_height_field(samples, width, depth));
}

TappaShape *shape_scaled(const TappaShape *inner, const float scale[3]) {
	ScaledShapeSettings s((const Shape *)inner, v3(scale));
	ShapeSettings::ShapeResult r = s.Create();
	return r.HasError() ? nullptr : own(r.Get());
}

TappaShape *shape_with_com(const TappaShape *inner, const float com[3]) {
	const Shape *shape = (const Shape *)inner;
	Vec3 offset = v3(com) - shape->GetCenterOfMass();
	if (offset == Vec3::sZero()) {
		shape->AddRef();
		return (TappaShape *)shape;
	}
	OffsetCenterOfMassShapeSettings s(offset, shape);
	ShapeSettings::ShapeResult r = s.Create();
	return r.HasError() ? nullptr : own(r.Get());
}

TappaShape *shape_transformed(const TappaShape *inner, const float pos[3], const float rot[4]) {
	RotatedTranslatedShapeSettings s(v3(pos), Quat(rot[0], rot[1], rot[2], rot[3]), (const Shape *)inner);
	ShapeSettings::ShapeResult r = s.Create();
	return r.HasError() ? nullptr : own(r.Get());
}

TappaShape *shape_box_r(const float half[3], float radius) {
	init_jolt();
	return own(new BoxShape(v3(half), radius));
}

TappaShape *shape_convex_hull(const float *points, uint32_t n, float radius) {
	init_jolt();
	Array<Vec3> pts;
	for (uint32_t i = 0; i < n; i++) {
		pts.push_back(Vec3(points[i * 3], points[i * 3 + 1], points[i * 3 + 2]));
	}
	ConvexHullShapeSettings s(pts, radius);
	ShapeSettings::ShapeResult r = s.Create();
	return r.HasError() ? nullptr : own(r.Get());
}

// One static compound of n boxes; box i has half extents half[i*3], convex radius radii[i], centre centers[i*3], rotation rots[i*4] and reports user data ids[i].
TappaShape *shape_compound_boxes(const float *half, const float *radii, const float *centers, const float *rots, const uint32_t *ids, uint32_t n) {
	init_jolt();
	StaticCompoundShapeSettings s;
	for (uint32_t i = 0; i < n; i++) {
		ShapeRefC box = new BoxShape(Vec3(half[i * 3], half[i * 3 + 1], half[i * 3 + 2]), radii[i]);
		s.AddShape(Vec3(centers[i * 3], centers[i * 3 + 1], centers[i * 3 + 2]), Quat(rots[i * 4], rots[i * 4 + 1], rots[i * 4 + 2], rots[i * 4 + 3]), box, ids[i]);
	}
	ShapeSettings::ShapeResult r = s.Create();
	return r.HasError() ? nullptr : own(r.Get());
}

// A concave triangle soup (Godot's ConcavePolygonShape3D): `tris` is n_tris * 9 floats.
TappaShape *shape_triangle_mesh(const float *tris, uint32_t n_tris) {
	init_jolt();
	TriangleList list;
	for (uint32_t i = 0; i < n_tris; i++) {
		const float *t = tris + i * 9;
		list.push_back(Triangle(Float3(t[0], t[1], t[2]), Float3(t[3], t[4], t[5]), Float3(t[6], t[7], t[8])));
	}
	MeshShapeSettings settings(list);
	settings.mActiveEdgeCosThresholdAngle = cosf(deg_to_rad(50.0f));
	ShapeSettings::ShapeResult r = settings.Create();
	return r.HasError() ? nullptr : own(r.Get());
}

void body_set_shape(TappaWorld *w, uint32_t id, const TappaShape *s) {
	w->system.GetBodyInterface().SetShape(BodyID(id), (const Shape *)s, false, EActivation::DontActivate);
}

void body_set_load(TappaWorld *w, uint32_t id, const TappaShape *base, float mass, const float *spots, uint32_t n) {
	const Shape *shape = (const Shape *)base;
	MassProperties mp = shape->GetMassProperties();
	mp.ScaleToMass(mass);
	Vec3 own = shape->GetCenterOfMass();
	Vec3 com = own * mass;
	float total = mass;
	for (uint32_t i = 0; i < n; i++) {
		com += v3(spots + i * 4) * spots[i * 4 + 3];
		total += spots[i * 4 + 3];
	}
	com /= total;
	auto add = [&](Vec3 at, float kg) {
		Vec3 d = at - com;
		for (int r = 0; r < 3; r++) {
			for (int c = 0; c < 3; c++) {
				mp.mInertia(r, c) += kg * ((r == c ? d.LengthSq() : 0.0f) - d[r] * d[c]);
			}
		}
	};
	add(own, mass);
	for (uint32_t i = 0; i < n; i++) {
		add(v3(spots + i * 4), spots[i * 4 + 3]);
	}
	mp.mMass = total;
	mp.mInertia(3, 3) = 1.0f;
	TappaShape *moved = shape_with_com(base, &com.mF32[0]);
	w->system.GetBodyInterface().SetShape(BodyID(id), (const Shape *)moved, false, EActivation::Activate);
	((const Shape *)moved)->Release();
	BodyLockWrite lock(w->system.GetBodyLockInterface(), BodyID(id));
	if (lock.Succeeded()) {
		lock.GetBody().GetMotionProperties()->SetMassProperties(EAllowedDOFs::All, mp);
	}
}

uint32_t body_add_ex(TappaWorld *w, const TappaShape *s, const float p[3], const float q[4], uint32_t motion, uint32_t layer, uint32_t mask, float mass, uint32_t flags) {
	EMotionType type = motion == 0 ? EMotionType::Static : motion == 1 ? EMotionType::Kinematic : EMotionType::Dynamic;
	BodyCreationSettings bcs((const Shape *)s, RVec3(p[0], p[1], p[2]), Quat(q[0], q[1], q[2], q[3]), type, motion == 0 ? kStatic : kMoving);
	bcs.mUserData = (uint64)layer | ((uint64)mask << 32);
	bcs.mFriction = 1.0f;
	bcs.mRestitution = 0.0f;
	bcs.mLinearDamping = 0.0f;
	bcs.mAngularDamping = 0.0f;
	bcs.mMaxLinearVelocity = 500.0f;
	bcs.mMaxAngularVelocity = deg_to_rad(2700.0f);
	bcs.mAllowSleeping = (flags & 1) != 0;
	bcs.mMotionQuality = (flags & 2) ? EMotionQuality::LinearCast : EMotionQuality::Discrete;
	bcs.mUseManifoldReduction = (flags & 4) == 0;
	bcs.mEnhancedInternalEdgeRemoval = true;
	bcs.mAllowDynamicOrKinematic = true;
	if (motion == 2) {
		MassProperties mp = ((const Shape *)s)->GetMassProperties();
		if (mass > 0.0f) {
			mp.ScaleToMass(mass);
		}
		mp.mInertia(3, 3) = 1.0f;
		bcs.mOverrideMassProperties = EOverrideMassProperties::MassAndInertiaProvided;
		bcs.mMassPropertiesOverride = mp;
	} else {
		// Mesh and height-field shapes have no mass; a static body still gets motion properties and Jolt asserts on zero mass.
		MassProperties mp;
		mp.mMass = 1.0f;
		mp.mInertia = Mat44::sIdentity();
		bcs.mOverrideMassProperties = EOverrideMassProperties::MassAndInertiaProvided;
		bcs.mMassPropertiesOverride = mp;
	}
	BodyID id = w->system.GetBodyInterface().CreateAndAddBody(bcs, motion == 0 ? EActivation::DontActivate : EActivation::Activate);
	return id.GetIndexAndSequenceNumber();
}

void world_ragdoll_skip(TappaWorld *w, uint32_t id) {
	w->contacts.ragdoll_skip = id;
}

void body_remove(TappaWorld *w, uint32_t id) {
	BodyInterface &bi = w->system.GetBodyInterface();
	bi.RemoveBody(BodyID(id));
	bi.DestroyBody(BodyID(id));
}

void body_set_state(TappaWorld *w, uint32_t id, const float p[3], const float q[4], const float lin[3], const float ang[3]) {
	BodyInterface &bi = w->system.GetBodyInterface();
	BodyID b(id);
	bi.SetPositionAndRotation(b, RVec3(p[0], p[1], p[2]), Quat(q[0], q[1], q[2], q[3]), EActivation::DontActivate);
	BodyLockWrite lock(w->system.GetBodyLockInterface(), b);
	if (lock.Succeeded()) {
		MotionProperties *mp = lock.GetBody().GetMotionPropertiesUnchecked();
		mp->SetLinearVelocityClamped(v3(lin));
		mp->SetAngularVelocityClamped(v3(ang));
	}
}

uint32_t body_is_active(TappaWorld *w, uint32_t id) { return w->system.GetBodyInterface().IsActive(BodyID(id)) ? 1 : 0; }

void body_set_active(TappaWorld *w, uint32_t id, uint32_t active) {
	BodyInterface &bi = w->system.GetBodyInterface();
	if (active) {
		bi.ActivateBody(BodyID(id));
	} else {
		bi.DeactivateBody(BodyID(id));
	}
}

void body_add_force(TappaWorld *w, uint32_t id, const float f[3]) { w->system.GetBodyInterface().AddForce(BodyID(id), v3(f)); }

void body_add_force_at(TappaWorld *w, uint32_t id, const float f[3], const float p[3]) {
	w->system.GetBodyInterface().AddForce(BodyID(id), v3(f), RVec3(p[0], p[1], p[2]));
}

void body_add_torque(TappaWorld *w, uint32_t id, const float t[3]) { w->system.GetBodyInterface().AddTorque(BodyID(id), v3(t)); }

void body_add_impulse(TappaWorld *w, uint32_t id, const float i[3]) { w->system.GetBodyInterface().AddImpulse(BodyID(id), v3(i)); }

void body_add_impulse_at(TappaWorld *w, uint32_t id, const float i[3], const float p[3]) {
	w->system.GetBodyInterface().AddImpulse(BodyID(id), v3(i), RVec3(p[0], p[1], p[2]));
}

void body_add_torque_impulse(TappaWorld *w, uint32_t id, const float i[3]) { w->system.GetBodyInterface().AddAngularImpulse(BodyID(id), v3(i)); }

void body_mass_state(TappaWorld *w, uint32_t id, float out[16]) {
	BodyLockRead lock(w->system.GetBodyLockInterface(), BodyID(id));
	for (int i = 0; i < 16; i++) {
		out[i] = 0.0f;
	}
	if (!lock.Succeeded()) {
		return;
	}
	const Body &b = lock.GetBody();
	if (!b.IsDynamic()) {
		return;
	}
	const MotionProperties &mp = *b.GetMotionProperties();
	Mat44 local = mp.GetLocalSpaceInverseInertia();
	out[0] = local(0, 0);
	out[1] = local(1, 1);
	out[2] = local(2, 2);
	Mat44 world = b.GetInverseInertia();
	for (int r = 0; r < 3; r++) {
		for (int c = 0; c < 3; c++) {
			out[3 + r * 3 + c] = world(r, c);
		}
	}
	out[12] = mp.GetInverseMass();
	RVec3 com = b.GetCenterOfMassPosition();
	out[13] = (float)com.GetX();
	out[14] = (float)com.GetY();
	out[15] = (float)com.GetZ();
}

uint32_t cast_ray(TappaWorld *w, const float from[3], const float to[3], uint32_t mask, uint32_t exclude, float out[7], uint32_t *body_out) {
	RVec3 origin(from[0], from[1], from[2]);
	Vec3 vector = Vec3(to[0] - from[0], to[1] - from[1], to[2] - from[2]);
	RRayCast ray(origin, vector);
	RayCastSettings settings;
	settings.mTreatConvexAsSolid = false;
	settings.mBackFaceModeTriangles = EBackFaceMode::CollideWithBackFaces;
	ClosestHitCollisionCollector<CastRayCollector> collector;
	RayBodyFilter filter;
	filter.mask = mask;
	filter.exclude = exclude == 0xFFFFFFFFu ? BodyID() : BodyID(exclude);
	w->system.GetNarrowPhaseQuery().CastRay(ray, settings, collector, {}, {}, filter);
	if (!collector.HadHit()) {
		return 0;
	}
	const RayCastResult &hit = collector.mHit;
	RVec3 point = ray.GetPointOnRay(hit.mFraction);
	Vec3 normal = Vec3::sZero();
	{
		BodyLockRead lock(w->system.GetBodyLockInterface(), hit.mBodyID);
		if (lock.Succeeded()) {
			normal = lock.GetBody().GetWorldSpaceSurfaceNormal(hit.mSubShapeID2, point);
		}
	}
	if (normal.Dot(vector) > 0) {
		normal = -normal;
	}
	out[0] = (float)point.GetX();
	out[1] = (float)point.GetY();
	out[2] = (float)point.GetZ();
	out[3] = normal.GetX();
	out[4] = normal.GetY();
	out[5] = normal.GetZ();
	out[6] = hit.mFraction;
	*body_out = hit.mBodyID.GetIndexAndSequenceNumber();
	return 1;
}

uint32_t contact_count(TappaWorld *w) { return (uint32_t)w->contacts.list.size(); }

void contact_get(TappaWorld *w, uint32_t i, float out[7], uint32_t ids[4]) {
	const Contact &c = w->contacts.list[i];
	for (int k = 0; k < 7; k++) {
		out[k] = c.v[k];
	}
	ids[0] = c.a;
	ids[1] = c.b;
	ids[2] = c.sub_a;
	ids[3] = c.sub_b;
}

}

extern "C" {

uint32_t contact_point_count(TappaWorld *w) { return (uint32_t)w->contacts.points.size(); }

void contact_point_get(TappaWorld *w, uint32_t i, float out[12], uint32_t ids[4]) {
	const ContactPoint &c = w->contacts.points[i];
	for (int k = 0; k < 12; k++) {
		out[k] = c.v[k];
	}
	ids[0] = c.a;
	ids[1] = c.b;
	ids[2] = c.sub_a;
	ids[3] = c.sub_b;
}

// Godot's CapsuleShape3D: `height` is the full length including both caps.
TappaShape *shape_capsule(float radius, float height) {
	init_jolt();
	const Shape *s = new CapsuleShape(0.5f * (height - 2.0f * radius), radius);
	s->AddRef();
	return (TappaShape *)s;
}

}

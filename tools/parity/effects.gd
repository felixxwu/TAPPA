extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes build/parity/effects.jsonl: the real dust, tyre mark, wheel debris, engine smoke and exhaust flame nodes run over scripted drives, for crates/parity/tests/effects.rs.
# Every number is an f32 hex bit pattern. Per tick: the inputs the nodes read, then every particle or mark segment spawned that tick; every CHECK_EVERY ticks the whole live set.

const DT := 1.0 / 60.0
const SEED := 20260101
const CHECK_EVERY := 15
const MOUNTS := [Vector3(-0.8, 0.0, -1.3), Vector3(0.8, 0.0, -1.3), Vector3(-0.8, 0.0, 1.3), Vector3(0.8, 0.0, 1.3)]
const SMOKE_LOCAL := Vector3(0.1, 0.4, 1.25)
const PIPES := [Vector4(0.35, 0.28, 1.25, 0.0), Vector4(-0.35, 0.28, 1.25, 20.0)]

# speed m/s, slide = car heading minus travel heading (rad), yaw_rate rad/s, steer rad, spin = rear wheel omega,
# grip = combined usage per wheel (front, rear), long = rear long usage, force N, surface = road/tarmac bands.
const SCENARIOS := {
	"burnout": {"ticks": 360, "surface": "tarmac"},
	"drift_gravel": {"ticks": 480, "surface": "gravel"},
	"drift_tarmac": {"ticks": 480, "surface": "tarmac"},
	"handbrake": {"ticks": 420, "surface": "mixed"},
	"offroad": {"ticks": 480, "surface": "strip"},
	"launch": {"ticks": 480, "surface": "gravel"},
	"damaged_engine": {"ticks": 420, "surface": "gravel"},
	"rain": {"ticks": 360, "surface": "mixed", "wet": true, "sun": 0.6},
	"snow": {"ticks": 360, "surface": "snowroad", "snow": 0.5, "sun": 0.85},
}


class FakeWheel extends Node3D:
	var front := false
	var contact := true
	var steering := 0.0
	var use_as_steering := false
	var use_as_traction := false

	func is_in_contact() -> bool:
		return contact


class FakeEngine extends RefCounted:
	var misfire_count := 0
	var limiter_cut_count := 0
	var nitrous_delivering := false


class FakeTerrain extends Node:
	var kind := "gravel"

	func surface_at(x: float, z: float) -> Vector2:
		match kind:
			"tarmac":
				return Vector2(1.0, 1.0)
			"mixed":
				return Vector2(1.0, 1.0 if fposmod(z, 80.0) < 40.0 else 0.0)
			"strip":
				return Vector2(1.0 if absf(x) < 4.0 else 0.0, 0.0)
			"snowroad":
				return Vector2(0.7, 0.0)
		return Vector2(1.0, 0.0)


class FakeDrivetrain extends RefCounted:
	var car: Node3D
	var terrain := FakeTerrain.new()
	var engine := FakeEngine.new()
	var all_wheels: Array = []
	var omega := {}
	var grip := {}
	var long_grip := {}
	var force := {}

	func velocity_at(point: Vector3) -> Vector3:
		return car.linear_velocity + car.angular_velocity.cross(point - car.global_position)

	func wheel_forward(wheel: Node3D) -> Vector3:
		var n := Vector3.UP
		var fwd := (-car.global_transform.basis.z).rotated(car.global_transform.basis.y, wheel.steering)
		return (fwd - n * n.dot(fwd)).normalized()

	func wheel_omega(wheel: Node3D) -> float:
		return omega[wheel]

	func wheel_grip_usage(wheel: Node3D) -> float:
		return grip[wheel]

	func wheel_long_grip_usage(wheel: Node3D) -> float:
		return long_grip[wheel]

	func wheel_force_n(wheel: Node3D) -> float:
		return force[wheel]

	func is_wheel_driven(wheel: Node3D) -> bool:
		return not wheel.front


class FakeCar extends Node3D:
	var linear_velocity := Vector3.ZERO
	var angular_velocity := Vector3.ZERO
	var drivetrain: RefCounted
	var engine_smoke_local := Vector3.ZERO
	var exhaust_locals := PackedVector4Array()


static func _bits64(v: float) -> String:
	var b := PackedByteArray()
	b.resize(8)
	b.encode_double(0, v)
	return "%016x" % b.decode_u64(0)


static func _bits(v: float) -> String:
	var b := PackedByteArray()
	b.resize(4)
	b.encode_float(0, v)
	return "%08x" % b.decode_u32(0)


static func _v(v: Vector3) -> Array:
	return [v.x, v.y, v.z].map(_bits)


static func _t(t: Transform3D) -> Array:
	var b := t.basis
	return [b.x.x, b.x.y, b.x.z, b.y.x, b.y.y, b.y.z, b.z.x, b.z.y, b.z.z, t.origin.x, t.origin.y, t.origin.z].map(_bits)


static func _floats(a: PackedFloat32Array, from: int, n: int) -> Array:
	var out := []
	for i in n:
		out.append(_bits(a[from + i]))
	return out


# The scripted drive: what the car and its tyres are doing at tick i.
static func _state(name: String, i: int) -> Dictionary:
	var s := {"speed": 0.0, "slide": 0.0, "yaw_rate": 0.0, "steer": 0.0, "spin": 0.0, "grip_f": 0.3, "grip_r": 0.3, "long": 0.0, "force": 1500.0,
		"contact": true, "misfire": 0, "limiter": 0, "nitrous": false}
	var tt := float(i) / 60.0
	match name:
		"burnout":
			s.speed = minf(tt * 0.5, 2.5)
			s.spin = 70.0
			s.grip_r = 2.2
			s.long = 2.0
			s.force = 6000.0
		"drift_gravel", "drift_tarmac":
			s.speed = 18.0 + 4.0 * sin(tt * 0.9) if i > 40 else 18.0 * float(i) / 40.0
			s.slide = 0.45 * sin(tt * 1.3) if i > 90 else 0.0
			s.yaw_rate = 0.7 * cos(tt * 1.3) if i > 90 else 0.0
			s.steer = -0.3 * sin(tt * 1.3)
			s.grip_f = 1.7
			s.grip_r = 1.9
			s.force = 5200.0
			s.spin = s.speed / 0.35 * 1.1
		"handbrake":
			s.speed = maxf(22.0 - 5.0 * maxf(tt - 1.0, 0.0), 3.0)
			if i > 60 and i < 300:
				s.spin = 0.0
				s.slide = minf(float(i - 60) / 80.0, 1.2)
				s.yaw_rate = 2.4
				s.grip_r = 2.4
				s.grip_f = 1.0
				s.long = 2.5
				s.force = 6500.0
			else:
				s.spin = s.speed / 0.35
				s.grip_r = 0.7
				s.force = 800.0
		"offroad":
			s.speed = 14.0 + 3.0 * sin(tt)
			s.yaw_rate = 0.35 * sin(tt * 0.8)
			s.spin = s.speed / 0.35 * 1.6
			s.long = 1.4 if i % 120 < 80 else 0.2
			s.grip_r = 1.0
			s.contact = (i % 150) < 130
		"launch":
			s.speed = minf(tt * 7.0, 30.0)
			s.spin = (s.speed + 12.0) / 0.35
			s.grip_r = 1.8 if i < 120 else 0.9
			s.long = 1.6 if i < 120 else 0.4
			s.force = 7000.0
			s.limiter = i / 45
			s.nitrous = i >= 200 and i < 260
		"damaged_engine":
			s.speed = minf(tt * 4.0, 20.0)
			s.spin = s.speed / 0.35
			s.misfire = i / 14 + (3 * ((i / 100) % 3) if i > 120 else 0) + (i / 90 if i > 200 else 0)
		"rain", "snow":
			s.speed = minf(tt * 6.0, 22.0)
			s.slide = 0.2 * sin(tt)
			s.yaw_rate = 0.3 * cos(tt)
			s.spin = s.speed / 0.35 * 1.3
			s.grip_f = 1.6
			s.grip_r = 1.7
			s.long = 1.2
			s.force = 4500.0
	return s


static func export(dir: String) -> void:
	var f := FileAccess.open(dir.path_join("effects.jsonl"), FileAccess.WRITE)
	for name: String in SCENARIOS:
		await _scenario(f, name, SCENARIOS[name])
	_weather(f)
	f.close()


static func _weather(f: FileAccess) -> void:
	var root := (Engine.get_main_loop() as SceneTree).root
	var out := []
	var holder := Node3D.new()
	root.add_child(holder)
	var kinds := {"rain": ["rain", 600, 0.0, 0.0], "sand": ["sand", 500, 45.0, 10.0], "snow": ["snow", 1800, 200.0, 2.4]}
	for key: String in kinds:
		var k: Array = kinds[key]
		var field: GPUParticles3D = WeatherField.spawn(holder, k[0], k[1], k[2], k[3])
		var proc := field.process_material as ParticleProcessMaterial
		var quad := field.draw_pass_1 as QuadMesh
		var mat := quad.material as StandardMaterial3D
		out.append({"kind": key, "amount": field.amount, "lifetime": _bits(field.lifetime), "box": _v(proc.emission_box_extents),
			"dir": _v(proc.direction), "spread": _bits(proc.spread), "vmin": _bits(proc.initial_velocity_min), "vmax": _bits(proc.initial_velocity_max),
			"quad": [_bits(quad.size.x), _bits(quad.size.y)], "color": [mat.albedo_color.r, mat.albedo_color.g, mat.albedo_color.b, mat.albedo_color.a].map(_bits)})
		field.free()
	holder.free()
	f.store_line(JSON.stringify({"weather": out}))


static func _scenario(f: FileAccess, name: String, spec: Dictionary) -> void:
	var root := (Engine.get_main_loop() as SceneTree).root
	var cfg: GameConfig = Config.data
	var saved := {"weather": cfg.weather, "weather_sun_mult": cfg.weather_sun_mult, "deep_snow_drag": cfg.deep_snow_drag}
	cfg.weather = WeatherLibrary.WEATHER_RAIN if spec.get("wet", false) else WeatherLibrary.WEATHER_DRY
	cfg.weather_sun_mult = spec.get("sun", 1.0)
	cfg.deep_snow_drag = spec.get("snow", 0.0)
	RngStreams.reseed(SEED)

	var car := FakeCar.new()
	car.engine_smoke_local = SMOKE_LOCAL
	car.exhaust_locals = PackedVector4Array(PIPES)
	var dt := FakeDrivetrain.new()
	dt.car = car
	dt.terrain.kind = spec.surface
	car.drivetrain = dt
	for m: Vector3 in MOUNTS:
		var w := FakeWheel.new()
		w.front = m.z < 0.0
		w.use_as_steering = w.front
		w.use_as_traction = not w.front
		car.add_child(w)
		dt.all_wheels.append(w)
		dt.omega[w] = 0.0
		dt.grip[w] = 0.0
		dt.long_grip[w] = 0.0
		dt.force[w] = 0.0
	var dust := DustPuffs.new()
	var debris := WheelParticles.new()
	var smoke := EngineSmoke.new()
	var flames := ExhaustFlames.new()
	var marks := TireMarks.new()
	root.add_child.call_deferred(car)
	root.add_child.call_deferred(dust)
	root.add_child.call_deferred(debris)
	root.add_child.call_deferred(smoke)
	root.add_child.call_deferred(flames)
	root.add_child.call_deferred(marks)
	await root.get_tree().process_frame
	for n: Node in [dust, debris, smoke, flames, marks]:
		n.set_physics_process(false)
	car.set_physics_process(false)
	dust.setup(car)
	debris.setup(car)
	smoke.setup(car)
	flames.setup(car)
	marks.setup(car, dt.terrain)

	var frames := []
	for fr in flames._frames:
		var img: Image = fr.get_image()
		frames.append(img.get_data().hex_encode())
	f.store_line(JSON.stringify({"scenario": name, "seed": SEED, "ticks": spec.ticks, "wet": spec.get("wet", false), "sun": _bits(spec.get("sun", 1.0)),
		"snow": _bits(spec.get("snow", 0.0)), "surface": spec.surface, "smoke_local": _v(SMOKE_LOCAL), "pipes": PIPES.map(func(p: Vector4) -> Array: return [p.x, p.y, p.z, p.w].map(_bits)),
		"flame_frames": frames, "mounts": MOUNTS.map(_v)}))

	var pos := Vector3(0.0, 0.0, 0.0)
	var yaw := 0.0
	var prev := {"dust": _life_copy(dust), "debris": _life_copy(debris), "smoke": _life_copy(smoke)}
	var prev_last: Array = []
	prev_last.resize(4)
	for i in int(spec.ticks):
		var s := _state(name, i)
		yaw += s.yaw_rate * DT
		var heading := Basis(Vector3.UP, yaw)
		var travel := Basis(Vector3.UP, yaw - s.slide) * Vector3(0, 0, -1)
		car.linear_velocity = travel * s.speed
		car.angular_velocity = Vector3.UP * s.yaw_rate
		pos += car.linear_velocity * DT
		car.global_transform = Transform3D(heading, pos)
		for k in 4:
			var w: FakeWheel = dt.all_wheels[k]
			w.global_position = pos + heading * MOUNTS[k] + Vector3(0, 0.35, 0)
			w.steering = s.steer if w.front else 0.0
			w.contact = s.contact
			var rear := not w.front
			dt.omega[w] = s.spin if rear else s.speed / 0.35
			dt.grip[w] = s.grip_r if rear else s.grip_f
			dt.long_grip[w] = s.long if rear else 0.0
			dt.force[w] = s.force
		dt.engine.misfire_count = s.misfire
		dt.engine.limiter_cut_count = s.limiter
		dt.engine.nitrous_delivering = s.nitrous

		var inputs := {"car": _t(car.global_transform), "vel": _v(car.linear_velocity), "wheels": []}
		for k in 4:
			var w: FakeWheel = dt.all_wheels[k]
			var cp := Vector3(w.global_position.x, w.global_position.y - cfg.wheel_radius, w.global_position.z)
			var surf: Vector2 = dt.terrain.surface_at(w.global_position.x, w.global_position.z)
			inputs.wheels.append({"c": w.contact, "p": _v(w.global_position), "v": _v(dt.velocity_at(cp)), "fwd": _v(dt.wheel_forward(w)),
				"om": _bits64(dt.omega[w]), "gu": _bits64(dt.grip[w]), "lu": _bits64(dt.long_grip[w]), "fn": _bits64(dt.force[w]),
				"drv": dt.is_wheel_driven(w), "front": w.front, "surf": [surf.x, surf.y].map(_bits)})
		inputs["eng"] = [s.misfire, s.limiter, s.nitrous]

		dust._timed_physics_process(DT)
		debris._timed_physics_process(DT)
		smoke._timed_physics_process(DT)
		flames._timed_physics_process(DT)
		marks._timed_physics_process(DT)

		var row := {"t": i, "in": inputs, "dust": _spawned(dust, prev["dust"], 16), "wp": _spawned(debris, prev["debris"], 16), "es": _spawned(smoke, prev["smoke"], 16)}
		var seg := []
		for k in 4:
			var last = marks._last_pos[k]
			var emitted = last != null and last != prev_last[k]
			prev_last[k] = last
			if emitted:
				var pr: Array = marks._pairs[k]
				var q: Array = pr[pr.size() - 1]
				seg.append([k, _v(q[0]), _v(q[1]), q[2], [q[3].r, q[3].g, q[3].b, q[3].a].map(_bits)])
		row["seg"] = seg
		row["ex"] = [flames.is_lit(), _bits(flames._burn_timer), flames._frame, _bits(flames._flash_left), _v(flames._flash_pos)]
		if i % CHECK_EVERY == 0:
			var cp_marks := []
			for k in 4:
				cp_marks.append([marks.segment_count(k), marks.ribbon_verts(k).size()])
			row["cp"] = {"dust": _live(dust), "wp": _live(debris), "es": _live(smoke), "marks": cp_marks}
		f.store_line(JSON.stringify(row))
		prev = {"dust": _life_copy(dust), "debris": _life_copy(debris), "smoke": _life_copy(smoke)}

	for key: String in saved:
		cfg.set(key, saved[key])
	for n: Node in [car, dust, debris, smoke, flames, marks]:
		n.free()


static func _life_copy(p: CpuParticlePool) -> int:
	return p._next


# Slots written this tick: the ring cursor advanced from `before` to its current slot.
static func _spawned(p: CpuParticlePool, before: int, stride: int) -> Array:
	var out := []
	var n := (p._next - before + p._max) % p._max
	for j in n:
		var i := (before + 1 + j) % p._max
		out.append([i, _v(p._pos[i]), _v(p._vel[i]), _bits(p._life[i]), _floats(p._buffer, i * stride, stride)])
	return out


static func _live(p: CpuParticlePool) -> Array:
	var out := []
	for i in p._max:
		if p._life[i] > 0.0:
			out.append([i, _v(p._pos[i]), _bits(p._life[i]), _floats(p._buffer, i * 16, 16)])
	return out

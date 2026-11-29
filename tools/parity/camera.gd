extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes build/parity/camera.jsonl: the real chase camera stepped over a scripted drive, for crates/parity/tests/camera.rs.
# Every number is an f32 hex bit pattern. One header line per variant (config overrides, gravity), then one row per tick.

const DT := 1.0 / 60.0
const TICKS := 720
const VARIANTS := {
	"default": {},
	"stress": {"shake_speed_gain": 0.3, "shake_wheelspin_gain": 0.5, "chase_tilt_pitch_gain": 0.25, "chase_look_ahead_ratio": 0.0},
}


class FakeDrivetrain extends RefCounted:
	var engine: EngineSim
	var spin := 0.0

	func drive_wheelspin_excess() -> float:
		return spin


class FakeCar extends RigidBody3D:
	var drivetrain: RefCounted
	var half := 2.3

	func half_length() -> float:
		return half


static func _bits(v: float) -> String:
	var b := PackedByteArray()
	b.resize(4)
	b.encode_float(0, v)
	return "%08x" % b.decode_u32(0)


static func _t(t: Transform3D) -> Array:
	var b := t.basis
	return [b.x.x, b.x.y, b.x.z, b.y.x, b.y.y, b.y.z, b.z.x, b.z.y, b.z.z, t.origin.x, t.origin.y, t.origin.z].map(_bits)


static func _v(v: Vector3) -> Array:
	return [v.x, v.y, v.z].map(_bits)


static func export(dir: String) -> void:
	var f := FileAccess.open(dir.path_join("camera.jsonl"), FileAccess.WRITE)
	for name: String in VARIANTS:
		await _variant(f, name, VARIANTS[name])
	f.close()


static func _variant(f: FileAccess, name: String, overrides: Dictionary) -> void:
	var root := (Engine.get_main_loop() as SceneTree).root
	var saved := {}
	for key: String in overrides:
		saved[key] = Config.data.get(key)
		Config.data.set(key, overrides[key])
	var car := FakeCar.new()
	car.gravity_scale = 0.0
	var dt := FakeDrivetrain.new()
	dt.engine = EngineSim.new(GameConfig.new())
	var cam: Camera3D = load("res://scripts/chase_camera.gd").new()
	cam.target = car
	root.add_child.call_deferred(car)
	root.add_child.call_deferred(cam)
	await root.get_tree().process_frame
	cam.set_physics_process(false)
	cam._seated_base = NAN
	cam._have_prev_vel = false
	cam._tilt_vel_target = null
	cam.make_current()
	for key: String in saved:
		Config.data.set(key, saved[key])
	f.store_line(JSON.stringify({"variant": name, "overrides": overrides, "gravity": _bits(Platform.gravity()), "ticks": TICKS}))

	var pos := Vector3(10.0, 2.0, -5.0)
	for i in TICKS:
		var yaw := 0.9 * sin(i * 0.02) + (1.5 if i >= 360 else 0.0)
		var speed := 0.0
		if i >= 30 and i < 60:
			speed = 0.5
		elif i >= 60 and i < 300:
			speed = 60.0 * float(i - 60) / 240.0
		elif i >= 300 and i < 400:
			speed = 60.0 - 0.55 * float(i - 300)
		elif i >= 430:
			speed = minf(float(i - 430) * 0.4, 35.0)
		var car_basis := Basis.from_euler(Vector3(0.05 * sin(i * 0.07), yaw, 0.08 * sin(i * 0.05)))
		var travel := (-car_basis.z).rotated(Vector3.UP, 0.3 * sin(i * 0.05))
		travel.y = 0.0
		var vel := travel.normalized() * speed + Vector3.UP * (3.0 * sin(i * 0.3))
		if i == 500:
			pos += Vector3(100.0, 50.0, 0.0)
		pos += vel * DT
		car.global_transform = Transform3D(car_basis, pos)
		car.linear_velocity = vel
		var nitrous := i >= 200 and i < 260
		var spin = null
		if i < 100:
			car.drivetrain = null
		else:
			car.drivetrain = dt
			dt.spin = 0.4 + 0.4 * sin(i * 0.1)
			dt.engine.nitrous_delivering = nitrous
			spin = _bits(dt.spin)
		var stick := 0.0
		if i >= 150 and i < 200:
			Input.action_press(&"look_right", 0.6)
			stick = 0.6
		elif i == 200:
			Input.action_release(&"look_right")
		var look = null
		if i == 300:
			look = 0.5
		elif i == 301:
			look = -0.2
		if look != null:
			cam.look_by(look)
		if i == 600:
			cam.clear_current()
		elif i == 640:
			cam.make_current()
		var current: bool = cam.current
		cam._timed_physics_process(DT)
		f.store_line(JSON.stringify({"car": _t(car.global_transform), "vel": _v(car.linear_velocity), "half": _bits(car.half),
			"nitrous": nitrous and car.drivetrain != null, "spin": spin, "look": null if look == null else _bits(look),
			"stick": _bits(stick), "current": current, "cam": _t(cam.global_transform), "fov": _bits(cam.fov),
			"yaw": _bits(cam._look_yaw)}))
	Input.action_release(&"look_right")
	cam.free()
	car.free()

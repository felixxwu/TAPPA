extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes build/parity/car_visual.jsonl for crates/parity/tests/car_visual.rs: the live level_view car driven by scripted inputs,
# one row per physics tick with the inputs, the body and every wheel's node and drawn Visual transform (car-local), steer and spin angle and the lamp state.
# Every number is an f32 hex bit pattern. Runs in a child Godot with single-threaded physics, like drive.gd, so the wheel nodes are current.

const TICKS := 1000
const SETTLE := 60
const CAR := "mx5"
const NAMES := ["WheelFL", "WheelFR", "WheelRL", "WheelRR"]

# Each segment: first tick, strengths by action name.
const SCRIPT := [
	[0, {"steer_left": 1.0}],
	[40, {"steer_right": 1.0}],
	[80, {}],
	[160, {"accelerate": 1.0}],
	[260, {"accelerate": 1.0, "steer_left": 1.0}],
	[340, {"accelerate": 1.0, "steer_right": 1.0}],
	[420, {"accelerate": 1.0}],
	[520, {"accelerate": 0.6, "steer_left": 0.5}],
	[580, {"brake_reverse": 1.0, "handbrake": 1.0}],
	[640, {"accelerate": 1.0}],
	[700, {"accelerate": 1.0, "steer_left": 1.0, "handbrake": 1.0}],
	[760, {"brake_reverse": 1.0}],
	[840, {"brake_reverse": 1.0, "steer_right": 1.0}],
	[920, {}],
]


class Driver extends Node:
	var car: VehicleBody3D
	var file: FileAccess
	var tick := 0
	var done := false

	func _physics_process(_delta: float) -> void:
		if done:
			return
		if tick > 0:
			file.store_line(JSON.stringify(_row(tick - 1)))
		if tick >= TICKS:
			done = true
			return
		var strengths := _strengths(tick)
		var row := TickInput.pack(strengths, [])
		TickInput.apply(row)
		tick += 1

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

	func _strengths(t: int) -> Dictionary:
		var out := {}
		for seg: Array in SCRIPT:
			if t >= int(seg[0]):
				out = seg[1]
		return out

	func _row(t: int) -> Dictionary:
		var wheels := []
		for n in NAMES:
			var w := car.get_node(n) as VehicleWheel3D
			var visual: Node3D = car.drivetrain.visuals[w]
			wheels.append({"local": _t(w.transform), "visual": _t(car.global_transform.affine_inverse() * visual.global_transform),
				"steer": _bits(w.steering), "spin": _bits(car.drivetrain.spin_angle[w]), "contact": w.is_in_contact()})
		var inp := _strengths(t)
		return {"tick": t, "input": Array(TickInput.pack(inp, []).slice(0, 10)).map(_bits),
			"body": _t(car.global_transform), "lv": _v(car.linear_velocity), "av": _v(car.angular_velocity), "wheels": wheels,
			"brake_lamp": _bits(car.brake_lamp), "night": _bits(HeadlightCone.amount(Config.data))}


static func export(dir: String) -> void:
	if "--child" in OS.get_cmdline_user_args():
		await _drive(dir)
		return
	var cfg := ProjectSettings.globalize_path("res://override.cfg")
	if FileAccess.file_exists(cfg):
		printerr("parity car_visual: override.cfg already exists; move it away first")
		return
	FileAccess.open(cfg, FileAccess.WRITE).store_string("[physics]\n3d/run_on_separate_thread=false\n")
	var output := []
	var code := OS.execute(OS.get_executable_path(), ["--headless", "--fixed-fps", "60", "--path", ProjectSettings.globalize_path("res://"),
		"res://tools/parity_export.tscn", "--", "--only=car_visual", "--out=" + dir, "--child"], output, true)
	DirAccess.remove_absolute(cfg)
	if code != 0 or not FileAccess.file_exists(dir.path_join("car_visual.jsonl")):
		printerr("parity car_visual: child failed (exit %d): %s" % [code, "".join(output).right(2000)])


static func _drive(dir: String) -> void:
	var tree := Engine.get_main_loop() as SceneTree
	var root := tree.root
	await tree.process_frame
	Save.set_setting(LevelView.SAVED_POSE_KEY, null)
	Config.data.adaptive_enabled = false
	Benchmark.golden = true
	Benchmark.active = true
	Config.data.threaded_chunk_build = false
	Config.data.threaded_tree_build = false
	var world: Node = load(Scenes.WORLD).instantiate()
	root.add_child(world)
	var car := world.get_node("Car") as VehicleBody3D
	car.apply_car(maxi(CarLibrary.index_of(CAR), 0))
	var pause := world.get_node("PauseMenu")
	while not pause.is_armed():
		await tree.process_frame
	var view := world.get_node("Level") as LevelView
	for t: Dictionary in view.level.get("teleports", []):
		if String(t.get("name", "")) == Config.data.level_spawn_teleport:
			car.reset_to(view.teleport_pose(Vector2(float(t["x"]), float(t["z"])), Vector3.FORWARD))
			break
	var start := car.global_transform
	for i in SETTLE:
		await tree.physics_frame
	var f := FileAccess.open(dir.path_join("car_visual.jsonl"), FileAccess.WRITE)
	var hard := []
	for n in NAMES:
		hard.append(Driver._v(car.drivetrain.hardpoints[car.get_node(n)]))
	f.store_line(JSON.stringify({"hardpoints": hard, "car": CAR, "start": Driver._t(start), "names": NAMES, "ticks": TICKS, "settle": SETTLE}))
	var d := Driver.new()
	d.process_physics_priority = -100
	d.car = car
	d.file = f
	root.add_child(d)
	while not d.done:
		await tree.physics_frame
	f.close()
	TickInput.apply(TickInput.pack({}, []))
	tree.quit(0)

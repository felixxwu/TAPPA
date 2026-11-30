extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes build/parity/crowd_hit.jsonl for crates/parity/tests/crowd_hit.rs: the live level_view car is driven at a spectator group of the real level at a set speed,
# then moved far away. One row per physics tick holds the car's pose and every live group index, plus the target group's members, who still stands and its ragdolls.
# Floats are f32 hex bit patterns. Runs in a child Godot with single-threaded physics, like drive.gd.

const FILE := "crowd_hit.jsonl"
const SETTLE := 60
const HIT_TICKS := 360
const AWAY_TICKS := 480
const SPEED := 16.0
const START_M := 60.0
const CAR := "mx5"


class Driver extends Node:
	var car: VehicleBody3D
	var view: LevelView
	var file: FileAccess
	var group_index := 0
	var target := Vector2.ZERO
	var away: Transform3D
	var tick := 0
	var done := false

	func _physics_process(_delta: float) -> void:
		if done:
			return
		if tick > 0:
			file.store_line(JSON.stringify(_row()))
		if tick >= HIT_TICKS + AWAY_TICKS:
			done = true
			return
		if tick == HIT_TICKS:
			car.reset_to(away)
		var strengths := {}
		if tick < HIT_TICKS:
			var here := Vector2(car.global_position.x, car.global_position.z)
			var fwd := -car.global_transform.basis.z
			var want := (target - here).normalized()
			var side := fwd.x * want.y - fwd.z * want.x
			var slow := Vector2(car.linear_velocity.x, car.linear_velocity.z).length() < SPEED
			strengths = {"accelerate": 1.0 if slow else 0.0}
			strengths["steer_left" if side < 0.0 else "steer_right"] = clampf(absf(side) * 3.0, 0.0, 1.0)
		TickInput.apply(TickInput.pack(strengths, []))
		tick += 1

	func _row() -> Dictionary:
		var live := []
		var spectators: LevelSpectators = view._spectators
		for i: int in spectators._live:
			live.append(i)
		var row := {"tick": tick - 1, "car": car_state(car), "live": live}
		var g: SpectatorGroup = spectators._live.get(group_index)
		if g != null and is_instance_valid(g):
			var bodies := []
			for b in g._ragdolls:
				bodies.append(_t(b.global_transform))
			row["pos"] = _flat2(g._pos)
			row["up"] = Array(g._upright).map(func(u: int) -> int: return u)
			row["yaw"] = Array(g._yaw).map(_bits)
			row["bodies"] = bodies
		return row

	static func car_state(car: VehicleBody3D) -> Dictionary:
		var b := car.global_transform.basis
		return {"o": _v(car.global_transform.origin), "v": _v(car.linear_velocity), "w": _v(car.angular_velocity), "z": _v(b.z), "t": _t(car.global_transform)}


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


	static func _flat2(v: PackedVector2Array) -> Array:
		var out := []
		for p in v:
			out.append(_bits(p.x))
			out.append(_bits(p.y))
		return out


static func export(dir: String) -> void:
	if "--child" in OS.get_cmdline_user_args():
		await _drive(dir)
		return
	var cfg := ProjectSettings.globalize_path("res://override.cfg")
	if FileAccess.file_exists(cfg):
		printerr("parity crowd_hit: override.cfg already exists; move it away first")
		return
	FileAccess.open(cfg, FileAccess.WRITE).store_string("[physics]\n3d/run_on_separate_thread=false\n")
	var output := []
	var code := OS.execute(OS.get_executable_path(), ["--headless", "--fixed-fps", "60", "--path", ProjectSettings.globalize_path("res://"),
		"res://tools/parity_export.tscn", "--", "--only=crowd_hit", "--out=" + dir, "--child"], output, true)
	DirAccess.remove_absolute(cfg)
	if code != 0 or not FileAccess.file_exists(dir.path_join(FILE)):
		printerr("parity crowd_hit: child failed (exit %d): %s" % [code, "".join(output).right(2000)])


# The first group, in level order, with a straight run-up of few trees; the start is START_M back from it along the clearest of eight bearings.
static func _pick(view: LevelView) -> Dictionary:
	var best := {}
	var best_trees := 1 << 30
	var groups: Array = view._spectators.groups
	for i in groups.size():
		var g: Dictionary = groups[i]
		var c := Vector2(g.x, g.z)
		for k in 8:
			var dir := Vector2.from_angle(k * TAU / 8.0)
			var start := c - dir * START_M
			var trees := LevelSpectators.tree_points_near(view._bake, c - dir * START_M * 0.5, START_M * 0.6)
			var n := 0
			for t in trees:
				var along := (t - start).dot(dir)
				if along > 0.0 and along < START_M and absf((t - start).cross(dir)) < 3.0:
					n += 1
			if n < best_trees:
				best_trees = n
				best = {"index": i, "dir": dir, "start": start, "centre": c}
		if best_trees == 0:
			break
	return best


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
	var pick := _pick(view)
	var start: Vector2 = pick["start"]
	var heading := Vector3(pick["dir"].x, 0.0, pick["dir"].y)
	car.reset_to(view.teleport_pose(start, heading))
	for i in SETTLE:
		await tree.physics_frame
	var pose := Transform3D(Basis.looking_at(heading, Vector3.UP), Vector3(start.x, view.height_at(start.x, start.y) + 1.0, start.y))
	car.reset_to(pose)
	await tree.physics_frame
	car.linear_velocity = heading * SPEED
	await tree.physics_frame
	view._spectators.restart(Vector2(car.global_position.x, car.global_position.z))
	var away_at: Vector2 = pick["centre"] + pick["dir"] * 600.0
	var f := FileAccess.open(dir.path_join(FILE), FileAccess.WRITE)
	f.store_line(JSON.stringify({"car": CAR, "group": pick["index"], "start": Driver.car_state(car), "groups": view._spectators.groups.size(),
		"hit_ticks": HIT_TICKS, "away": Driver._t(view.teleport_pose(away_at, heading))}))
	var d := Driver.new()
	d.process_physics_priority = -100
	d.car = car
	d.view = view
	d.file = f
	d.group_index = pick["index"]
	d.target = pick["centre"]
	d.away = view.teleport_pose(away_at, heading)
	root.add_child(d)
	while not d.done:
		await tree.physics_frame
	f.close()
	TickInput.apply(TickInput.pack({}, []))
	tree.quit(0)

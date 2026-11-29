extends RefCounted
# Writes jolt_probe.json for crates/parity/tests/jolt_probe.rs: a free body under scripted forces (R1) and wheel-shaped rays against Hafren's collision tiles (R2).
# Every number is an f32 bit pattern (an int), so the Rust side restores exactly what Godot held.

const Replay := preload("res://benchmark/level_replay.gd")
const FILE := "jolt_probe.json"
const TICKS := 120
const RAY_COUNT := 2000
const BOX_HALF := Vector3(0.9, 0.5, 2.2)
const MASS := 1200.0
const COM := Vector3(0.0, -0.3, 0.1)
const LINEAR_DAMP := 0.1
const ANGULAR_DAMP := 0.3
const NEAR_TILES := 4
const MID_TILES := 2


static func export(dir: String) -> void:
	var tree := Engine.get_main_loop() as SceneTree
	var out := {"dt": _bits(1.0 / float(Engine.physics_ticks_per_second)), "gravity": float(ProjectSettings.get_setting("physics/3d/default_gravity"))}
	await tree.process_frame
	out["r1"] = await _free_body(tree)
	out["r2"] = await _rays(tree)
	var f := FileAccess.open(dir.path_join(FILE), FileAccess.WRITE)
	f.store_string(JSON.stringify(out))
	f.close()


static func _bits(v: float) -> int:
	return PackedFloat32Array([v]).to_byte_array().decode_u32(0)


static func _vec(v: Vector3) -> Array:
	return [_bits(v.x), _bits(v.y), _bits(v.z)]


static func _floats(a: PackedFloat32Array) -> Array:
	var bytes := a.to_byte_array()
	var out := []
	for i in a.size():
		out.append(bytes.decode_u32(i * 4))
	return out


static func _actions(t: int) -> Array:
	var s := float(t)
	var f := Vector3(sin(s * 0.7) * 3000.0, 4000.0 + cos(s * 0.3) * 500.0, cos(s * 1.1) * 2500.0)
	var at := Vector3(0.8 * sin(s * 0.5), -0.2, 1.5 * cos(s * 0.4))
	match t % 6:
		0:
			return [{"kind": "force", "v": _vec(f), "at": _vec(at), "godot": [f, at]}]
		1:
			return [{"kind": "central_force", "v": _vec(f), "godot": [f]}]
		2:
			return [{"kind": "torque", "v": _vec(f * 0.5), "godot": [f * 0.5]}]
		3:
			return [{"kind": "impulse", "v": _vec(f * 0.01), "at": _vec(at), "godot": [f * 0.01, at]}]
		4:
			return []
		_:
			return [
				{"kind": "force", "v": _vec(Vector3.ZERO), "at": _vec(at), "godot": [Vector3.ZERO, at]},
				{"kind": "central_impulse", "v": _vec(f * 0.02), "godot": [f * 0.02]},
				{"kind": "torque_impulse", "v": _vec(f * 0.005), "godot": [f * 0.005]},
			]


static func _apply(body: RigidBody3D, a: Dictionary) -> void:
	var g: Array = a["godot"]
	match a["kind"]:
		"force": body.apply_force(g[0], g[1])
		"central_force": body.apply_central_force(g[0])
		"torque": body.apply_torque(g[0])
		"impulse": body.apply_impulse(g[0], g[1])
		"central_impulse": body.apply_central_impulse(g[0])
		"torque_impulse": body.apply_torque_impulse(g[0])


static func _body_row(body: RigidBody3D) -> Dictionary:
	var q := Quaternion(body.global_transform.basis)
	return {
		"pos": _vec(body.global_position),
		"rot": [_bits(q.x), _bits(q.y), _bits(q.z), _bits(q.w)],
		"lin": _vec(body.linear_velocity),
		"ang": _vec(body.angular_velocity),
	}


static func _free_body(tree: SceneTree) -> Dictionary:
	var body := RigidBody3D.new()
	body.mass = MASS
	body.center_of_mass_mode = RigidBody3D.CENTER_OF_MASS_MODE_CUSTOM
	body.center_of_mass = COM
	body.linear_damp_mode = RigidBody3D.DAMP_MODE_REPLACE
	body.linear_damp = LINEAR_DAMP
	body.angular_damp_mode = RigidBody3D.DAMP_MODE_REPLACE
	body.angular_damp = ANGULAR_DAMP
	var shape := BoxShape3D.new()
	shape.size = BOX_HALF * 2.0
	var cs := CollisionShape3D.new()
	cs.shape = shape
	body.add_child(cs)
	body.position = Vector3(3.0, 60.0, -2.0)
	body.rotation = Vector3(0.2, 0.5, -0.1)
	body.linear_velocity = Vector3(4.0, 0.0, 2.0)
	body.angular_velocity = Vector3(0.3, -0.2, 0.5)
	tree.root.add_child(body)
	await tree.physics_frame
	var rows := []
	var actions := []
	var mass := {}
	for t in TICKS + 1:
		await tree.physics_frame
		rows.append(_body_row(body))
		if t == 0:
			var st := PhysicsServer3D.body_get_direct_state(body.get_rid())
			var tensor := st.inverse_inertia_tensor
			var rm := []
			for r in 3:
				for c in 3:
					rm.append(_bits(tensor[c][r]))
			mass = {"inv_inertia": _vec(st.inverse_inertia), "inv_inertia_tensor": rm, "inv_mass": _bits(st.inverse_mass), "com": _vec(st.center_of_mass)}
		if t < TICKS:
			var acts := _actions(t)
			for a: Dictionary in acts:
				_apply(body, a)
			var plain := []
			for a: Dictionary in acts:
				var d := a.duplicate()
				d.erase("godot")
				plain.append(d)
			actions.append(plain)
	body.queue_free()
	await tree.physics_frame
	return {
		"half": _vec(BOX_HALF), "mass": _bits(MASS), "com": _vec(COM), "linear_damp": _bits(LINEAR_DAMP), "angular_damp": _bits(ANGULAR_DAMP),
		"mass_state": mass, "rows": rows, "actions": actions,
	}


static func _tile_record(streamer: LevelStreamer, t: Vector2i, mid: bool) -> Dictionary:
	var s := streamer.settings
	var stride := s.near_stride_m
	var heights := PackedFloat32Array()
	var grid_n := int(s.near_tile_m / stride) + 1
	var off := Vector2i.ZERO
	if mid:
		var c := streamer._chunk_of_tile(t)
		stride = s.mid_stride_m
		heights = streamer._chunks[c].mid_heights
		grid_n = int(s.chunk_m / stride) + 1
		off = (t - c * streamer._tiles_per_chunk()) * int(s.near_tile_m / stride)
	else:
		heights = streamer._tiles[t].near_heights
	var n := int(s.near_tile_m / stride) + 1
	var samples := LevelStreamer.tile_samples(heights, grid_n + 2, n, off)
	var half := s.near_tile_m * 0.5
	return {
		"mid": mid, "n": n, "stride": _bits(stride),
		"pos": _vec(Vector3(t.x * s.near_tile_m + half, 0.0, t.y * s.near_tile_m + half)),
		"samples": _floats(samples),
		"_samples": samples,
		"_stride": stride,
		"_pos": Vector3(t.x * s.near_tile_m + half, 0.0, t.y * s.near_tile_m + half),
	}


static func _pick_tiles(streamer: LevelStreamer, focus: Vector2) -> Array:
	var tile_m := streamer.settings.near_tile_m
	var center := func(t: Vector2i) -> float: return (Vector2(t) * tile_m + Vector2.ONE * tile_m * 0.5).distance_to(focus)
	var near := []
	for t: Vector2i in streamer._tiles:
		if not streamer._tiles[t].near_heights.is_empty():
			near.append(t)
	near.sort_custom(func(a: Vector2i, b: Vector2i) -> bool: return center.call(a) < center.call(b))
	var mid := []
	for c: Vector2i in streamer._chunks:
		if streamer._chunks[c].mid_heights.is_empty():
			continue
		for t in streamer._tiles_of_chunk(c):
			if not (streamer._tiles.has(t) and not streamer._tiles[t].near_heights.is_empty()):
				mid.append(t)
	mid.sort_custom(func(a: Vector2i, b: Vector2i) -> bool: return center.call(a) < center.call(b))
	var out := []
	for t: Vector2i in near.slice(0, NEAR_TILES):
		out.append(_tile_record(streamer, t, false))
	for t: Vector2i in mid.slice(0, MID_TILES):
		out.append(_tile_record(streamer, t, true))
	return out


static func _boot_streamer(tree: SceneTree) -> Array:
	var ticks: PackedFloat32Array = FileAccess.open(Replay.DEFAULT_PATH, FileAccess.READ).get_var()["ticks"]
	var was_golden: bool = Benchmark.golden
	Benchmark.golden = true
	Save.profile_path = Replay.FIXTURE_PROFILE_PATH
	Save.profile = Save._default_profile()
	Save.save_disabled = true
	var world: Node = (load(Scenes.WORLD) as PackedScene).instantiate()
	tree.root.add_child.call_deferred(world)
	await tree.process_frame
	var view := world.get_node("Level") as LevelView
	await view.loaded
	var streamer := view._streamer
	var marker := Node3D.new()
	world.add_child(marker)
	streamer.focus = marker
	var p := Vector3(ticks[9], ticks[10], ticks[11])
	marker.global_position = p
	await streamer.prefill_async()
	var tiles := _pick_tiles(streamer, Vector2(p.x, p.z))
	world.queue_free()
	await tree.process_frame
	Benchmark.golden = was_golden
	return tiles


static func _rays(tree: SceneTree) -> Dictionary:
	var tiles: Array = await _boot_streamer(tree)
	var bodies := []
	for tile: Dictionary in tiles:
		var shape := HeightMapShape3D.new()
		shape.map_width = tile["n"]
		shape.map_depth = tile["n"]
		shape.map_data = tile["_samples"]
		var cs := CollisionShape3D.new()
		cs.shape = shape
		var st: float = tile["_stride"]
		cs.scale = Vector3(st, 1.0, st)
		var body := StaticBody3D.new()
		body.position = tile["_pos"]
		body.add_child(cs)
		tree.root.add_child(body)
		bodies.append([body, tile, st])
	await tree.physics_frame
	await tree.physics_frame
	var space := tree.root.world_3d.direct_space_state
	var rng := RandomNumberGenerator.new()
	rng.seed = 7
	var rays := []
	for i in RAY_COUNT:
		var b: Array = bodies[i % bodies.size()]
		var body: StaticBody3D = b[0]
		var tile: Dictionary = b[1]
		var stride: float = b[2]
		var n: int = tile["n"]
		var samples: PackedFloat32Array = tile["_samples"]
		var half := stride * float(n - 1) * 0.5
		var x := rng.randf_range(-half - 0.5, half + 0.5)
		var z := rng.randf_range(-half - 0.5, half + 0.5)
		if i % 4 == 0:
			var edge: float = [-half, half][rng.randi() % 2] + [0.0, 0.001, -0.001][rng.randi() % 3]
			if rng.randi() % 2 == 0:
				x = edge
			else:
				z = edge
			if i % 8 == 0:
				x = edge
				z = [-half, half][rng.randi() % 2]
		var gx := clampi(roundi((x + half) / stride), 0, n - 1)
		var gz := clampi(roundi((z + half) / stride), 0, n - 1)
		var y := samples[gz * n + gx] + rng.randf_range(-0.2, 0.9)
		var dir := (Basis(Vector3.RIGHT, rng.randf_range(-0.6, 0.6)) * Basis(Vector3.FORWARD, rng.randf_range(-0.6, 0.6))) * Vector3.DOWN
		var from := body.position + Vector3(x, y, z)
		var to := from + dir * rng.randf_range(0.5, 1.3)
		var q := PhysicsRayQueryParameters3D.create(from, to, 1)
		var hit := space.intersect_ray(q)
		var rec := {"from": _vec(from), "to": _vec(to), "hit": not hit.is_empty()}
		if not hit.is_empty():
			rec["point"] = _vec(hit["position"])
			rec["normal"] = _vec(hit["normal"])
		rays.append(rec)
	for b in bodies:
		(b[0] as StaticBody3D).queue_free()
	await tree.physics_frame
	var out_tiles := []
	for tile: Dictionary in tiles:
		var t := tile.duplicate()
		for k in ["_samples", "_stride", "_pos"]:
			t.erase(k)
		out_tiles.append(t)
	return {"tiles": out_tiles, "rays": rays}

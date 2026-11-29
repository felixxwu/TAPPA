extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes planner.jsonl: at each replay sample (every SAMPLE_M along both hand-driven runs) a car at rest there makes the live streamer plan and finish every job; each row is what exists after, for crates/parity/tests/planner.rs.

const Replay := preload("res://benchmark/level_replay.gd")
const SAMPLE_M := 50.0
const FILE := "planner.jsonl"
const RECORDINGS := [Replay.DEFAULT_PATH, "res://benchmark/runs/hafren_free.rec"]


static func export(dir: String) -> void:
	var points := []
	for path: String in RECORDINGS:
		var ticks: PackedFloat32Array = FileAccess.open(path, FileAccess.READ).get_var()["ticks"]
		var last := Vector3.INF
		for i in floori(ticks.size() / float(Replay.STRIDE)):
			var o := i * Replay.STRIDE + 9
			var p := Vector3(ticks[o], ticks[o + 1], ticks[o + 2])
			if last == Vector3.INF or p.distance_to(last) >= SAMPLE_M:
				last = p
				points.append(p)
	var was_golden: bool = Benchmark.golden
	Benchmark.golden = true
	Save.profile_path = Replay.FIXTURE_PROFILE_PATH
	Save.profile = Save._default_profile()
	Save.save_disabled = true
	var tree := Engine.get_main_loop() as SceneTree
	var world: Node = (load(Scenes.WORLD) as PackedScene).instantiate()
	tree.root.add_child.call_deferred(world)
	await tree.process_frame
	var view := world.get_node("Level") as LevelView
	await view.loaded
	var marker := Node3D.new()
	world.add_child(marker)
	var streamer: LevelStreamer = view._streamer
	streamer.focus = marker
	var out := FileAccess.open(dir.path_join(FILE), FileAccess.WRITE)
	for p: Vector3 in points:
		marker.global_position = p
		await streamer.prefill_async()
		await tree.physics_frame
		out.store_line(JSON.stringify(_row(streamer, p)))
	out.close()
	world.queue_free()
	await tree.process_frame
	Benchmark.golden = was_golden


static func _keys(d: Dictionary) -> Array:
	var out := []
	for k: Vector2i in d:
		out.append(k)
	out.sort_custom(func(a: Vector2i, b: Vector2i) -> bool: return a.y < b.y or (a.y == b.y and a.x < b.x))
	return out.map(func(k: Vector2i) -> Array: return [k.x, k.y])


static func _row(s: LevelStreamer, p: Vector3) -> Dictionary:
	var here := Vector2(p.x, p.z)
	var far := {}
	var mid := {}
	for c: Vector2i in s._chunks:
		var st: LevelStreamer.ChunkState = s._chunks[c]
		if st.far_mesh != null:
			far[c] = true
		if st.mid_mesh != null:
			mid[c] = true
	var near := {}
	var bodies := []
	for t: Vector2i in s._tiles:
		var ts: LevelStreamer.TileState = s._tiles[t]
		if ts.near_mesh != null:
			near[t] = true
		if ts.body != null:
			bodies.append([t.x, t.y, ts.body_level])
	bodies.sort_custom(func(a: Array, b: Array) -> bool: return a[1] < b[1] or (a[1] == b[1] and a[0] < b[0]))
	var horizon := {}
	for b: Vector2i in s._horizon:
		if (s._horizon[b] as LevelStreamer.HorizonState).mesh != null:
			horizon[b] = true
	var wanted := s.wanted_near_tiles(here, Vector2.ZERO)
	return {"pos": [p.x, p.z], "clock_us": s._clock_us, "far": _keys(far), "mid": _keys(mid), "near": _keys(near), "bodies": bodies,
		"horizon": _keys(horizon), "wanted": _keys(wanted)}

extends RefCounted
# Docs: features/rust-sim.md — update in the same change as this file.
# Writes collision.jsonl: at each replay sample (every SAMPLE_M along both hand-driven runs) the static collision shapes within RADIUS_M, as built by the live level.

const Replay := preload("res://benchmark/level_replay.gd")
const SAMPLE_M := 50.0
const RADIUS_M := 60.0
const FILE := "collision.jsonl"
const EXTRA := [Vector3(599.304, -67.181, -1699.039)]  # where the car-step golden first hits something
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
	points.append_array(EXTRA)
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
	view._streamer.focus = marker
	var out := FileAccess.open(dir.path_join(FILE), FileAccess.WRITE)
	for p: Vector3 in points:
		marker.global_position = p
		await view._streamer.prefill_async()
		view._trees.update(p, p)
		await tree.physics_frame
		out.store_line(JSON.stringify({"pos": [p.x, p.y, p.z], "bodies": _bodies(world, p)}))
	out.close()
	world.queue_free()
	await tree.process_frame
	Benchmark.golden = was_golden


static func _bodies(root: Node, p: Vector3) -> Array:
	var out := []
	for node in root.find_children("*", "StaticBody3D", true, false):
		var body := node as StaticBody3D
		var rid := body.get_rid()
		var first := 0
		if body.get_parent() is LevelTrees.Hitboxes:
			first = (body.get_parent() as LevelTrees.Hitboxes).first
		var xf := PhysicsServer3D.body_get_state(rid, PhysicsServer3D.BODY_STATE_TRANSFORM) as Transform3D
		var shapes := []
		for k in PhysicsServer3D.body_get_shape_count(rid):
			var shape := PhysicsServer3D.body_get_shape(rid, k)
			var type := PhysicsServer3D.shape_get_type(shape)
			var at := xf * PhysicsServer3D.body_get_shape_transform(rid, k)
			if Vector2(at.origin.x - p.x, at.origin.z - p.z).length() > RADIUS_M:
				continue
			var data = PhysicsServer3D.shape_get_data(shape)
			if type == PhysicsServer3D.SHAPE_HEIGHTMAP:
				data = {"width": data["width"], "depth": data["depth"], "heights": Array(data["heights"]) if Vector2(at.origin.x - p.x, at.origin.z - p.z).length() < 30.0 else []}
			shapes.append({"k": k, "type": type, "data": _plain(data), "xf": _flat(at)})
		if not shapes.is_empty():
			out.append({"name": str(body.get_path()), "kind": _kind(body), "first": first, "layer": PhysicsServer3D.body_get_collision_layer(rid),
				"mask": PhysicsServer3D.body_get_collision_mask(rid), "shapes": shapes})
	return out


static func _kind(body: StaticBody3D) -> String:
	if body.name == &"EdgeWall":
		return "edge_wall"
	if str(body.name).begins_with("LogPile"):
		return "log_pile"
	var parent := body.get_parent()
	if parent is LevelBuildings:
		for s: Dictionary in (parent as LevelBuildings).shops.values():
			if s.body == body:
				return "shop"
		return "building"
	return ""


static func _flat(t: Transform3D) -> Array:
	var b := t.basis
	return [b.x.x, b.y.x, b.z.x, b.x.y, b.y.y, b.z.y, b.x.z, b.y.z, b.z.z, t.origin.x, t.origin.y, t.origin.z]


static func _plain(v: Variant) -> Variant:
	if v is Vector3:
		return [v.x, v.y, v.z]
	return v

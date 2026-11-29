extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes crowd.jsonl: a SpectatorGroup steered tick by tick while a stub car swings past its roadside members (R5). Row 0 holds the inputs, then one row per tick with the car and every member's position.

const FILE := "crowd.jsonl"
const TICKS := 420
const DT := 1.0 / 60.0
const MEMBERS := 28


class FakeCar:
	extends Node3D
	var linear_velocity := Vector3(15.0, 0.0, 0.0)

	func apply_soft_drag(_strength: float) -> void:
		pass


static func export(dir: String) -> void:
	var out := FileAccess.open(dir.path_join(FILE), FileAccess.WRITE)
	for wide in [false, true]:
		await _scenario(out, wide)
	out.close()


static func _scenario(out: FileAccess, wide: bool) -> void:
	Config.reset()
	Config.data.threaded_spectators = wide
	Config.data.threaded_spectator_min_members = 1
	var tree := Engine.get_main_loop() as SceneTree
	var rng := RandomNumberGenerator.new()
	rng.seed = 7
	var members := PackedVector2Array()
	for i in MEMBERS:
		members.append(Vector2(40.0 + (i % 14) * 3.0 + rng.randf_range(-1.0, 1.0), 4.0 + (i / 14) * 2.5 + rng.randf_range(-1.0, 1.0)))
	var trees := PackedVector2Array([Vector2(50.0, 8.0), Vector2(65.0, 10.0), Vector2(80.0, 6.5)])
	var road := {}
	var road_list := []
	var x := -30.0
	while x < 150.0:
		for z in [-2.0, -1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0]:
			var c := ScatterMath.cell_of(Vector2(x, z))
			if not road.has(c):
				road[c] = true
				road_list.append([c.x, c.y])
		x += 0.25
	var p: Dictionary = Config.data.spectator_params()
	p["seed"] = 3
	p["active_radius_m"] = 1000.0
	p["ragdoll_pool_size"] = 0
	var car := FakeCar.new()
	var group := SpectatorGroup.new()
	tree.root.add_child.call_deferred(car)
	tree.root.add_child.call_deferred(group)
	await tree.process_frame
	group.setup(members, car, null, road, SpatialGrid.of_points(trees, p["tree_cell_m"]), p)
	out.store_line(JSON.stringify({"wide": group._wide_ok(), "params": p, "members": _flat(members), "trees": _flat(trees), "road": road_list}))
	for t in TICKS:
		var cx := -10.0 + 15.0 * DT * t
		var cz := 4.0 * sin(cx / 20.0)
		car.global_position = Vector3(cx, 0.0, cz)
		group._physics_process(DT)
		var up := []
		for u in group._upright:
			up.append(u)
		out.store_line(JSON.stringify({"car": [car.global_position.x, car.global_position.z], "pos": _flat(group._pos), "up": up}))
	group.queue_free()
	car.queue_free()
	await tree.process_frame


static func _flat(v: PackedVector2Array) -> Array:
	var out := []
	for p in v:
		out.append(p.x)
		out.append(p.y)
	return out

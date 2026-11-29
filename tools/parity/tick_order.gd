extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes build/parity/tick_order.json: every live node of the world scene that runs per physics tick, in the order Godot calls it.
# Consecutive nodes of one script (the per-tile bush fields) collapse into one entry with a count.
# Godot orders _physics_process by process_physics_priority, then by tree order (parents first, children in order).

const SETTLE_FRAMES := 30


static func _walk(n: Node, out: Array) -> void:
	if n.is_physics_processing():
		var script := n.get_script() as Script
		out.append({"path": str(n.get_path()), "class": n.get_class(), "script": script.resource_path if script != null else "",
			"priority": n.process_physics_priority, "timed": n.has_method("_timed_physics_process"), "tree": out.size()})
	for c in n.get_children():
		_walk(c, out)


static func export(dir: String) -> void:
	var root := Engine.get_main_loop().root as Window
	await Engine.get_main_loop().process_frame
	var world: Node = load(Scenes.WORLD).instantiate()
	root.add_child(world)
	var pause := world.get_node("PauseMenu")
	while not pause.is_armed():
		await Engine.get_main_loop().process_frame
	for i in SETTLE_FRAMES:
		await Engine.get_main_loop().process_frame
	var nodes: Array = []
	_walk(root, nodes)
	nodes.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		return a["priority"] < b["priority"] or (a["priority"] == b["priority"] and a["tree"] < b["tree"]))
	var runs: Array = []
	for n: Dictionary in nodes:
		if not runs.is_empty() and runs[-1]["script"] == n["script"] and runs[-1]["priority"] == n["priority"]:
			runs[-1]["count"] += 1
		else:
			n["count"] = 1
			runs.append(n)
	var f := FileAccess.open(dir.path_join("tick_order.json"), FileAccess.WRITE)
	f.store_string(JSON.stringify(runs, "  ", true))
	f.close()
	world.queue_free()

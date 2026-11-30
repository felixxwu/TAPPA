extends RefCounted
# Docs: features/rust-sim.md — update in the same change as this file.
# Godot's sat-nav answers on Hafren's roads, for crates/parity/tests/route.rs: the route (sample ids, junction flags) between many point pairs,
# and the turn arrow's helpers (RouteArrow.nearest_point / next_junction / _ahead) for a car point near each route.
# route.json: {"cases": [{"from": [x10, z10], "to": [...], "p": [...], "ids": [...], "junction": [0/1...], "at": i, "next": i, "ahead": i}]}, coordinates in tenths of a metre.

const LEVEL := "res://tools/levels/hafren_5km.json"
const OUT := "route.json"
const RANDOM_PAIRS := 150


static func _pt(v: Vector2) -> Array:
	return [roundi(v.x * 10.0), roundi(v.y * 10.0)]


static func _from(a: Array) -> Vector2:
	return Vector2(a[0] / 10.0, a[1] / 10.0)


static func _ahead(pts: PackedVector2Array, i: int, metres: float) -> int:
	var d := 0.0
	while i < pts.size() - 1 and d < metres:
		d += pts[i].distance_to(pts[i + 1])
		i += 1
	return i


static func export(dir: String) -> void:
	var b := LevelBake.load_fresh(LEVEL)
	if b == null:
		push_error("route: no fresh bake for %s" % LEVEL)
		return
	var lvl: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(LEVEL))
	var roads := b._roads()
	var tps: Array = lvl["teleports"]
	var pairs: Array = []
	for t: Dictionary in tps:
		for d: Dictionary in t.get("deliveries", []):
			for o: Dictionary in tps:
				if o["name"] == d["to"]:
					pairs.append([Vector2(t["x"], t["z"]), Vector2(o["x"], o["z"])])
	var rng := RandomNumberGenerator.new()
	rng.seed = 5150
	for k in 40:
		var a: Dictionary = tps[rng.randi() % tps.size()]
		var c: Dictionary = tps[rng.randi() % tps.size()]
		pairs.append([Vector2(a["x"], a["z"]), Vector2(c["x"], c["z"])])
	for k in RANDOM_PAIRS:
		var pair: Array = []
		for e in 2:
			var i := rng.randi() % roads.sx.size()
			pair.append(Vector2(roads.sx[i] + rng.randf_range(-30.0, 30.0), roads.sz[i] + rng.randf_range(-30.0, 30.0)))
		pairs.append(pair)
	var cases: Array = []
	for pair: Array in pairs:
		var from := _from(_pt(pair[0]))
		var to := _from(_pt(pair[1]))
		var ids := roads.route_ids(from, to)
		var pts := PackedVector2Array()
		var junction: Array[bool] = []
		var jflags: Array = []
		for id in ids:
			pts.append(Vector2(roads.sx[id], roads.sz[id]))
			junction.append(roads.is_junction(id))
			jflags.append(1 if junction[-1] else 0)
		var p := _from(_pt(from + Vector2(rng.randf_range(-20.0, 20.0), rng.randf_range(-20.0, 20.0))))
		var at := RouteArrow.nearest_point(pts, p)
		var nj := RouteArrow.next_junction(pts, junction, at, RouteArrow.SHOW_M)
		cases.append({
			"from": _pt(from), "to": _pt(to), "p": _pt(p), "ids": Array(ids), "junction": jflags, "at": at, "next": nj,
			"ahead": _ahead(pts, nj, RouteArrow.EXIT_M) if nj >= 0 else -1})
	var f := FileAccess.open(dir.path_join(OUT), FileAccess.WRITE)
	f.store_string(JSON.stringify({"cases": cases}))
	f.close()

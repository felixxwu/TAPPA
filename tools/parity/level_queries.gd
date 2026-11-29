extends RefCounted
# Docs: features/rust-sim.md — update in the same change as this file.
# Godot's answers to the LevelBake queries at fixed points on Hafren, for crates/parity/tests/level.rs.
# level_queries.bin is little-endian f64s: the sample count, the spawn pose (12), then per sample X, Z and the 31 answers named in ROW.

const LEVEL := "res://tools/levels/hafren_5km.json"
const GRID_M := 97.0
const ROAD_STRIDE := 37
const ROAD_OFFSETS := [-12.0, -3.0, 0.0, 3.0, 12.0]
const OUT := "level_queries.bin"


static func _points(b: LevelBake) -> PackedVector2Array:
	var pts := PackedVector2Array()
	var half := b.size / 2.0 + 150.0
	var x := -half
	while x <= half:
		var z := -half
		while z <= half:
			pts.append(Vector2(x, z))
			z += GRID_M
		x += GRID_M
	for i in range(0, b.sx.size(), ROAD_STRIDE):
		for off: float in ROAD_OFFSETS:
			pts.append(Vector2(b.sx[i] + off, b.sz[i] - off * 0.5))
	for poly in b.patches:
		for q in poly:
			for off: float in ROAD_OFFSETS:
				pts.append(Vector2(q.x + off, q.y))
	return pts


static func _pose(f: FileAccess, t: Transform3D) -> void:
	for v: Vector3 in [t.basis.x, t.basis.y, t.basis.z, t.origin]:
		f.store_double(v.x)
		f.store_double(v.y)
		f.store_double(v.z)


static func _vec4(f: FileAccess, v: Vector4) -> void:
	for c in [v.x, v.y, v.z, v.w]:
		f.store_double(c)


static func export(dir: String) -> void:
	var b := LevelBake.load_fresh(LEVEL)
	if b == null:
		push_error("level_queries: no fresh bake for %s" % LEVEL)
		return
	var pts := _points(b)
	var f := FileAccess.open(dir.path_join(OUT), FileAccess.WRITE)
	f.store_double(pts.size())
	_pose(f, b.spawn_pose())
	var roads := b._roads()
	for i in pts.size():
		var p := pts[i]
		var x := p.x
		var z := p.y
		var ix := floori((x + b.size / 2.0) / b.cell())
		var iz := floori((z + b.size / 2.0) / b.cell())
		var fx := floori((x + b.size / 2.0) / LevelBake.FRAME_CELL)
		var fz := floori((z + b.size / 2.0) / LevelBake.FRAME_CELL)
		var facing := Vector3(1, 0, 0) if i % 2 == 0 else Vector3(-0.3, 0, 0.9)
		f.store_double(x)
		f.store_double(z)
		f.store_double(b.height(x, z))
		f.store_double(b.grid_height(ix, iz))
		_vec4(f, b.road_nearest(x, z))
		f.store_double(b.surface_at(x, z).x)
		f.store_double(b.surface_at(x, z).y)
		f.store_double(b.patch_distance(x, z))
		f.store_double(b.nearest_sample(x, z))
		_vec4(f, roads.road_frame(x, z))
		_vec4(f, b.frame_texel(fx, fz))
		f.store_double(b.frame_tarmac(fx, fz))
		_pose(f, b.road_pose(p, facing))
	f.close()

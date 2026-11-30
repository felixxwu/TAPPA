extends RefCounted
# Docs: features/renderer.md — update in the same change as this file.
# Writes build/parity/ao.json: LevelAO stamped with scripted boxes and trees, for crates/parity/tests/ao.rs. Floats are f32 hex bit patterns.

const SIZE := 120.0
const N := 61


static func _bits(v: float) -> String:
	var b := PackedByteArray()
	b.resize(4)
	b.encode_float(0, v)
	return "%08x" % b.decode_u32(0)


static func export(dir: String) -> void:
	var rng := RandomNumberGenerator.new()
	rng.seed = 11
	var ao := LevelAO.new(SIZE, N)
	var xf := PackedFloat32Array()
	for i in 90:
		var w := rng.randf_range(1.0, 9.0)
		var at := Vector2(rng.randf_range(-62.0, 62.0), rng.randf_range(-62.0, 62.0))
		xf.append_array([w, 0.0, 0.0, at.x, 0.0, 1.0, 0.0, 0.0, rng.randf_range(0.0, 2.0), 0.0, w, at.y])
	ao.stamp_trees(xf, 0.3)
	var boxes := []
	for i in 6:
		var rot := rng.randf_range(0.0, TAU)
		boxes.append({"x": rng.randf_range(-40.0, 40.0), "z": rng.randf_range(-40.0, 40.0), "rot": rot, "l": rng.randf_range(4.0, 14.0), "w": rng.randf_range(3.0, 8.0)})
		var b: Dictionary = boxes[i]
		ao.stamp_box(Vector2(b.x, b.z), Vector2.RIGHT.rotated(b.rot), Vector2(b.l, b.w) / 2.0, 3.0, 0.5)
	var shop := {"x": 5.0, "z": -7.0, "yaw": 0.7, "box": [-2.0, 6.0, -3.0, 4.0, 5.0]}
	var sb: Dictionary = LevelView.shop_box(shop)
	ao.stamp_box(sb.centre, sb.axis, sb.half, 1.5, 0.45)
	var f := FileAccess.open(dir.path_join("ao.json"), FileAccess.WRITE)
	f.store_string(JSON.stringify({
		"size": SIZE, "n": N,
		"trees": Array(xf).map(_bits),
		"boxes": boxes.map(func(b: Dictionary) -> Array: return [_bits(b.x), _bits(b.z), _bits(b.rot), _bits(b.l), _bits(b.w)]),
		"shop": {"x": _bits(shop.x), "z": _bits(shop.z), "yaw": _bits(shop.yaw), "box": shop.box.map(_bits), "centre": [_bits(sb.centre.x), _bits(sb.centre.y)], "axis": [_bits(sb.axis.x), _bits(sb.axis.y)], "half": [_bits(sb.half.x), _bits(sb.half.y)]},
		"ground": Array(ao.bytes), "tree_bytes": Array(ao.tree_bytes),
	}))

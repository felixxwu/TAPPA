extends RefCounted
# Writes build/parity/variant_hash.jsonl: Godot's hash() of ints, floats, strings and [cx, cz, seed, salt] arrays, plus ScatterMath.hash01, cell_of and RngStreams.make draws, for crates/parity/tests/hash.rs.
# Floats ride as 16-digit bit patterns; hashes and draws are 8-digit hex.


static func _bits64(v: float) -> String:
	var b := PackedByteArray()
	b.resize(8)
	b.encode_double(0, v)
	var u := b.decode_u64(0)
	return "%08x%08x" % [(u >> 32) & 0xFFFFFFFF, u & 0xFFFFFFFF]


static func _h(v: Variant) -> String:
	return "%08x" % (hash(v) & 0xFFFFFFFF)


static func _line(f: FileAccess, d: Dictionary) -> void:
	f.store_line(JSON.stringify(d))


static func export(dir: String) -> void:
	var f := FileAccess.open(dir.path_join("variant_hash.jsonl"), FileAccess.WRITE)
	var ints := [0, 1, -1, 2, 42, 255, 65535, 1000003, 2147483647, -2147483648, 4294967296, 9007199254740993, 9223372036854775807, -9223372036854775808]
	var r := RandomNumberGenerator.new()
	r.seed = 12345
	while ints.size() < 1000:
		ints.append(r.randi() - (r.randi() if ints.size() % 3 == 0 else 0))
	for i in ints:
		_line(f, {"op": "int", "in": str(i), "out": _h(i)})
	var floats := [0.0, -0.0, 1.0, -1.0, 0.5, 0.1, 3.14159, 1.0e-9, 1.0e300, -2.5e-300, INF, -INF, NAN]
	while floats.size() < 1000:
		floats.append((r.randf() - 0.5) * pow(10.0, r.randi_range(-6, 6)))
	for x in floats:
		_line(f, {"op": "float", "in": _bits64(x), "out": _h(x)})
	var strings := ["", "a", "foobar", "42/engine/0", "café ☃", "rally>end", "Hafren Forest>Penrhyn"]
	for n in 200:
		var s := ""
		for k in r.randi_range(1, 24):
			s += char(r.randi_range(32, 0x2FF))
		strings.append(s)
	for s in strings:
		_line(f, {"op": "string", "in": s, "out": _h(s)})
	for cx in range(-6, 7):
		for cz in range(-6, 7):
			for sv in [0, 7, -3, 123456789]:
				for salt in [0, 1, 99]:
					var arr := [cx * 37, cz * 53, sv, salt]
					_line(f, {"op": "array", "in": arr, "out": _h(arr)})
					_line(f, {"op": "hash01", "in": arr, "out": _bits64(ScatterMath.hash01(cx * 37, cz * 53, sv, salt))})
	for k in 100:
		var p := Vector2(r.randf_range(-500.0, 500.0), r.randf_range(-500.0, 500.0))
		var c := ScatterMath.cell_of(p)
		_line(f, {"op": "cell_of", "in": ["%08x" % _f32_bits(p.x), "%08x" % _f32_bits(p.y)], "out": [c.x, c.y]})
	for gs in [0, 1, 42, -7, 9007199254740993]:
		for name in ["engine", "level", "world", "audio/misfire", ""]:
			for id in [0, 1, 7]:
				RngStreams.reseed(gs)
				var g := RngStreams.make(name, id)
				var draws := []
				for k in 4:
					draws.append("%08x" % g.randi())
				_line(f, {"op": "stream", "seed": str(gs), "name": name, "id": id, "out": draws})
	f.close()


static func _f32_bits(v: float) -> int:
	var b := PackedByteArray()
	b.resize(4)
	b.encode_float(0, v)
	return b.decode_u32(0)

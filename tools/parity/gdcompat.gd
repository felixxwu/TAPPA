extends RefCounted
# Writes build/parity/gdcompat.jsonl: what Godot's RNG, scalar helpers, vector maths and Color.html compute, for crates/parity/tests/gdcompat.rs.
# Every number is a hex bit pattern (f32 as 8 digits, f64 as 16) so JSON never rounds; inputs ride in each line so Rust holds no copy.

const SEEDS := [0, 1, 42, 12345, 4294967296, 9007199254740993, -1, -7046029254386353131]
const TEXTS := ["", "a", "foobar", "42/engine/0", "-1/level/7", "café ☃"]
const COLORS := ["#f80", "#ff8800", "ff880080", "#f808", "#FFFFFF", "00000000", "#0a1B2c"]
const F64S := [-7.5, -1.0, -0.25, 0.0, 0.3, 1.0, 2.5, 6.0, 1.0e-6, 360.0]
const F32S := [-3.5, -1.0, 0.0, 0.25, 1.0, 2.0, 7.75, 0.001]


static func _bits32(v: float) -> String:
	var b := PackedByteArray()
	b.resize(4)
	b.encode_float(0, v)
	return "%08x" % b.decode_u32(0)


static func _bits64(v: float) -> String:
	var b := PackedByteArray()
	b.resize(8)
	b.encode_double(0, v)
	var u := b.decode_u64(0)
	return "%08x%08x" % [(u >> 32) & 0xFFFFFFFF, u & 0xFFFFFFFF]


static func _u32(v: int) -> String:
	return "%08x" % (v & 0xFFFFFFFF)


static func _u64(v: int) -> String:
	return "%08x%08x" % [(v >> 32) & 0xFFFFFFFF, v & 0xFFFFFFFF]


static func _f32s(vals: Array) -> Array:
	return vals.map(_bits32)


static func _v(v: Vector3) -> Array:
	return [_bits32(v.x), _bits32(v.y), _bits32(v.z)]


static func _b(b: Basis) -> Array:
	return _v(b.x) + _v(b.y) + _v(b.z)


static func _t(t: Transform3D) -> Array:
	return _b(t.basis) + _v(t.origin)


static func _vec(i: int, j: int) -> Vector3:
	return Vector3(F32S[i % F32S.size()], F32S[(i + j) % F32S.size()], F32S[(i * 3 + j + 1) % F32S.size()])


static func _line(f: FileAccess, op: String, args: Array, out: Array) -> void:
	f.store_line(JSON.stringify({"op": op, "in": args, "out": out}))


static func _rng_case(f: FileAccess, seed_value: int) -> void:
	var r := RandomNumberGenerator.new()
	r.seed = seed_value
	var out := []
	for i in 8:
		out.append(_u32(r.randi()))
	for i in 8:
		out.append(_bits32(r.randf()))
	for i in 8:
		out.append(_bits32(r.randf_range(-3.5, 7.25)))
	for i in 8:
		out.append(_u32(r.randi_range(-5, 10)))
	var saved := r.state
	out.append(_u64(saved))
	for i in 4:
		out.append(_u32(r.randi()))
	r.state = saved
	for i in 4:
		out.append(_u32(r.randi()))
	f.store_line(JSON.stringify({"op": "rng", "seed": seed_value, "out": out}))


static func _scalar_cases(f: FileAccess) -> void:
	for a in F64S:
		for b in F64S:
			for c in [-2.0, 0.0, 0.5, 1.0, 3.0, 5.0]:
				var args := [_bits64(a), _bits64(b), _bits64(c)]
				_line(f, "smoothstep", args, [_bits64(smoothstep(a, b, c))])
				_line(f, "lerpf", args, [_bits64(lerpf(a, b, c))])
				_line(f, "move_toward", args, [_bits64(move_toward(a, b, absf(c)))])
				_line(f, "clampf", args, [_bits64(clampf(a, minf(b, c), maxf(b, c)))])
				if not is_zero_approx(b):
					_line(f, "fposmod", args.slice(0, 2), [_bits64(fposmod(a, b))])
				_line(f, "wrapf", args, [_bits64(wrapf(a, minf(b, c), maxf(b, c)))])
	_line(f, "smoothstep", [_bits64(2.0), _bits64(2.0), _bits64(1.0)], [_bits64(smoothstep(2.0, 2.0, 1.0))])
	_line(f, "smoothstep", [_bits64(3.0), _bits64(3.0), _bits64(4.0)], [_bits64(smoothstep(3.0, 3.0, 4.0))])
	_line(f, "smoothstep", [_bits64(4.0), _bits64(1.0), _bits64(3.0)], [_bits64(smoothstep(4.0, 1.0, 3.0))])


static func _vector_cases(f: FileAccess) -> void:
	for i in 8:
		for j in 3:
			var a := _vec(i, j)
			var b := _vec(i + 2, j + 1)
			var ab := _v(a) + _v(b)
			_line(f, "vadd", ab, _v(a + b))
			_line(f, "vsub", ab, _v(a - b))
			_line(f, "vmul", ab, _v(a * b))
			_line(f, "vdot", ab, [_bits32(a.dot(b))])
			_line(f, "vcross", ab, _v(a.cross(b)))
			_line(f, "vdistance_to", ab, [_bits32(a.distance_to(b))])
			for w in [0.0, 0.3, 1.0, 1.5]:
				var aw := _v(a) + _v(b) + [_bits32(w)]
				_line(f, "vlerp", aw, _v(a.lerp(b, w)))
			for s in [-2.0, 0.5, 3.0]:
				var as_ := _v(a) + [_bits32(s)]
				_line(f, "vmul_s", as_, _v(a * s))
				_line(f, "vdiv_s", as_, _v(a / s))
				_line(f, "vlimit_length", as_, _v(a.limit_length(absf(s))))
				_line(f, "vrotated_up", as_, _v(a.rotated(Vector3.UP, s)))
				_line(f, "vrotated_right", as_, _v(a.rotated(Vector3.RIGHT, s)))
			_line(f, "vlength", _v(a), [_bits32(a.length())])
			_line(f, "vlength_squared", _v(a), [_bits32(a.length_squared())])
			_line(f, "vnormalized", _v(a), _v(a.normalized()))
			_line(f, "vis_zero_approx", _v(a), [_u32(1 if a.is_zero_approx() else 0)])
	_line(f, "vnormalized", _v(Vector3.ZERO), _v(Vector3.ZERO.normalized()))
	_line(f, "vis_zero_approx", _v(Vector3(0.000001, -0.000001, 0)), [_u32(1 if Vector3(0.000001, -0.000001, 0).is_zero_approx() else 0)])
	_line(f, "vlimit_length", _v(Vector3.ZERO) + [_bits32(1.0)], _v(Vector3.ZERO.limit_length(1.0)))


static func _basis_for(i: int) -> Basis:
	var axis := _vec(i, 1)
	if axis.length() == 0.0:
		axis = Vector3.UP
	return Basis(axis.normalized(), 0.37 * (i + 1)).scaled(Vector3(1.0 + 0.1 * i, 2.0, 0.5))


static func _basis_cases(f: FileAccess) -> void:
	for i in 8:
		var b := _basis_for(i)
		var m := _basis_for(i + 3)
		var v := _vec(i, 2)
		var bv := _b(b) + _v(v)
		_line(f, "bxform", bv, _v(b * v))
		_line(f, "bxform_inv", bv, _v(v * b))
		_line(f, "bmul", _b(b) + _b(m), _b(b * m))
		_line(f, "binverse", _b(b), _b(b.inverse()))
		_line(f, "btransposed", _b(b), _b(b.transposed()))
		_line(f, "bdeterminant", _b(b), [_bits32(b.determinant())])
		_line(f, "bscaled", _b(b) + _v(v), _b(b.scaled(v)))
		var axis := _vec(i, 2).normalized()
		if axis.length() > 0.0:
			for ang in [-1.2, 0.0, 0.7, 3.1]:
				_line(f, "baxis_angle", _v(axis) + [_bits32(ang)], _b(Basis(axis, ang)))
		var t := Transform3D(b, _vec(i, 0))
		var u := Transform3D(m, _vec(i + 1, 1))
		_line(f, "txform", _t(t) + _v(v), _v(t * v))
		_line(f, "txform_inv", _t(t) + _v(v), _v(v * t))
		_line(f, "tmul", _t(t) + _t(u), _t(t * u))
		_line(f, "taffine_inverse", _t(t), _t(t.affine_inverse()))
		var r := Transform3D(Basis(Vector3.UP, 0.4 * i), _vec(i, 0))
		_line(f, "tinverse", _t(r), _t(r.inverse()))


static func export(dir: String) -> void:
	var f := FileAccess.open(dir.path_join("gdcompat.jsonl"), FileAccess.WRITE)
	for s in SEEDS:
		_rng_case(f, s)
	for t in TEXTS:
		f.store_line(JSON.stringify({"op": "fnv", "text": t, "out": [_u32(RngStreams.fnv1a32(t))]}))
	for c in COLORS:
		var col := Color.html(c)
		f.store_line(JSON.stringify({"op": "color", "text": c, "out": _f32s([col.r, col.g, col.b, col.a])}))
	_scalar_cases(f)
	_vector_cases(f)
	_basis_cases(f)
	f.close()

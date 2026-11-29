extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes build/parity/adaptive.jsonl: the real AdaptiveController fed a scripted closed-loop frame series, for crates/parity/tests/adaptive.rs.
# Frame cost, draw calls and primitives are computed from the knob levels (the Rust test repeats the sums); per-frame outputs are the levels, at_floor and f64 bit patterns.

const FRAMES := 7200
const PER_LEVEL_MS := [1.5, 2.5, 0.8, 3.0]
const SPEC := [
	{"id": "a", "levels": 5, "weights": [1.0, 1.0, 2.0, 3.0, 4.0], "prior": 0.5},
	{"id": "b", "levels": 4, "weights": [1.0, 1.0, 1.0, 1.0], "prior": 0.3, "miss": true},
	{"id": "c", "levels": 3, "weights": [0.5, 0.5, 0.5], "prior": 0.2},
	{"id": "res", "levels": 4, "weights": [1.0, 1.0, 1.0, 1.0], "prior": 1.0, "last": true},
]


static func _bits(v: float) -> String:
	var b := PackedByteArray()
	b.resize(8)
	b.encode_double(0, v)
	return "%016x" % b.decode_u64(0)


static func _base(i: int) -> float:
	var t := i / 60.0
	var base := 10.0
	if t >= 20.0 and t < 40.0:
		base = 22.0
	elif t >= 40.0 and t < 70.0:
		base = 8.0
	elif t >= 70.0 and t < 100.0:
		base = 18.0
	elif t >= 100.0:
		base = 6.0
	return base + 0.8 * sin(i * 0.37)


static func export(dir: String) -> void:
	var c := AdaptiveController.new()
	for s: Dictionary in SPEC:
		var k := AdaptiveKnob.new()
		k.id = StringName(s["id"])
		k.name = s["id"]
		k.levels = s["levels"]
		k.level = k.top()
		var w: Array = s["weights"]
		k.weight = func(at: int) -> float: return w[at]
		k.prior_ms = s["prior"]
		k.cost_ms = k.prior_ms
		k.miss_target = s.get("miss", false)
		k.last_resort = s.get("last", false)
		c.knobs.append(k)
	var f := FileAccess.open(dir.path_join("adaptive.jsonl"), FileAccess.WRITE)
	var misses := 0
	for i in FRAMES:
		var now := i / 60.0
		if i == 4200:
			c.disturbed(now)
			f.store_line(JSON.stringify({"disturb": _bits(now)}))
		var interval := 1000.0 / 60.0
		if i == 2000:
			interval = 300.0
		var quiet := i % 700 > 40
		if i > 300 and i % 900 == 0:
			misses += 1
		var base := _base(i)
		var sum_levels := 0
		var cost := base
		for j in c.knobs.size():
			sum_levels += c.knobs[j].level
			cost += PER_LEVEL_MS[j] * c.knobs[j].level
		var draws := 100.0 + 40.0 * sum_levels
		var prims := 20000.0 + 8000.0 * sum_levels
		c.feed({"now_s": now, "cost_ms": cost, "budget_ms": 1000.0 / 60.0, "interval_ms": interval, "gpu_ms": 0.0,
			"draws": draws, "prims": prims, "quiet": quiet, "near_misses": misses})
		var levels := []
		for k in c.knobs:
			levels.append(k.level)
		f.store_line(JSON.stringify({"base": _bits(base), "interval": _bits(interval), "quiet": quiet, "misses": misses,
			"levels": levels, "at_floor": c.at_floor, "p90": _bits(c.p90_ms()), "cost_ms": _bits(c.knobs[0].cost_ms)}))
	f.close()

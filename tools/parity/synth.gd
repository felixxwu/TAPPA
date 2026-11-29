extends RefCounted
# Parity exporter for crates/synth: drives EngineAudioSynth through EngineAudioFeed on the cases in synth_cases.json.
# Writes synth.tapn: u32 LE header length, JSON header, then every case's mono f32 LE samples back to back.
# f64 values are written as 16 hex digits (little-endian bytes) so JSON never rounds them.

const CASES_PATH := "res://tools/parity/synth_cases.json"

const FLOAT_FIELDS := [
	"engine_idle_gain", "engine_noise_level", "engine_volume_db", "engine_master_volume_db",
	"engine_smoothing_rate", "engine_low_octave_mix", "engine_limiter_cut_level",
	"engine_limiter_crackle", "engine_soft_clip_drive", "engine_soft_clip_post_gain",
	"engine_turbo_whistle_gain", "engine_turbo_whistle_freq_min", "engine_turbo_whistle_freq_max",
	"engine_turbo_whistle_q", "engine_turbo_air_mix", "engine_turbo_bov_gain",
	"engine_turbo_bov_decay_ms", "engine_turbo_bov_flutter_amount", "engine_turbo_bov_flutter_hz",
	"engine_turbo_antilag_bang_gain", "engine_turbo_antilag_decay_ms",
	"engine_supercharger_whine_gain", "engine_nitrous_hiss_gain", "engine_gear_whine_gain",
	"engine_gear_whine_hz_per_mps",
]
const INT_FIELDS := ["engine_cylinders", "engine_harmonics"]
const BOOL_FIELDS := ["supercharger_enabled"]
const INPUT_FLOATS := ["rpm", "throttle", "boost", "turbo_spin", "wheel_speed"]
const INPUT_BOOLS := [
	"shift_cut", "fuel_cut", "limiting", "bov", "antilag", "nitrous_on", "nitrous_trigger", "nitrous_empty",
]


static func hex(v: float) -> String:
	var b := PackedByteArray()
	b.resize(8)
	b.encode_double(0, v)
	return b.hex_encode()


static func _apply(cfg: GameConfig, overrides: Dictionary) -> void:
	for key in overrides:
		var v = overrides[key]
		if key == "engine_firing_angles":
			var angles: Array[float] = []
			for a in v:
				angles.append(float(a))
			cfg.engine_firing_angles = angles
		elif key in INT_FIELDS:
			cfg.set(key, int(v))
		elif key in BOOL_FIELDS:
			cfg.set(key, bool(v))
		else:
			cfg.set(key, float(v))


static func _config_header(cfg: GameConfig) -> Dictionary:
	var out := {}
	for k in FLOAT_FIELDS:
		out[k] = hex(cfg.get(k))
	for k in INT_FIELDS:
		out[k] = int(cfg.get(k))
	for k in BOOL_FIELDS:
		out[k] = bool(cfg.get(k))
	var angles := []
	for a in cfg.engine_firing_angles:
		angles.append(hex(a))
	out["engine_firing_angles"] = angles
	return out


static func _expand(block: Array) -> Array:
	var frames := int(block[0])
	var spec: Dictionary = block[1]
	var chunk := int(spec.get("chunk", frames))
	var ramp: Dictionary = spec.get("ramp", {})
	var n := int(ceil(float(frames) / float(chunk)))
	var out := []
	for i in range(n):
		var inputs := {}
		for k in INPUT_FLOATS:
			var from := float(spec.get(k, 0.0))
			inputs[k] = lerpf(from, float(ramp[k]), (float(i) + 0.5) / float(n)) if ramp.has(k) else from
		for k in INPUT_BOOLS:
			inputs[k] = bool(spec.get(k, false))
		out.append([mini(chunk, frames - i * chunk), inputs])
	return out


static func export(dir: String) -> void:
	var parsed = JSON.parse_string(FileAccess.get_file_as_string(CASES_PATH))
	var mix_rate := float(parsed["mix_rate"])
	var header_cases := []
	var samples := PackedFloat32Array()
	var noise_hex := ""
	for spec in parsed["cases"]:
		var cfg := GameConfig.new()
		_apply(cfg, spec["config"])
		var synth := EngineAudioSynth.new(cfg, mix_rate)
		var feed := EngineAudioFeed.new(synth)
		if noise_hex.is_empty():
			noise_hex = synth._noise_table.to_byte_array().hex_encode()
		var phases := []
		for p in cfg.engine_firing_phases():
			phases.append(hex(p))
		var blocks := []
		var count := 0
		for block in spec["blocks"]:
			for b in _expand(block):
				var inputs: Dictionary = b[1]
				feed.publish(inputs["rpm"], inputs["throttle"], inputs["shift_cut"], inputs["fuel_cut"],
					inputs["limiting"], inputs["boost"], inputs["turbo_spin"], inputs["bov"], inputs["antilag"],
					inputs["nitrous_on"], inputs["nitrous_trigger"], inputs["nitrous_empty"], inputs["wheel_speed"])
				var buf := PackedVector2Array()
				buf.resize(b[0])
				feed.render(buf, b[0])
				for v in buf:
					samples.append(v.x)
				count += b[0]
				var row := {}
				for k in INPUT_FLOATS:
					row[k] = hex(inputs[k])
				for k in INPUT_BOOLS:
					row[k] = inputs[k]
				blocks.append([b[0], row])
		header_cases.append({
			"name": spec["name"], "config": _config_header(cfg), "firing_phases": phases,
			"blocks": blocks, "frames": count,
		})
	var header := JSON.stringify({"mix_rate": hex(mix_rate), "noise_table": noise_hex, "cases": header_cases})
	var head_bytes := header.to_utf8_buffer()
	var f := FileAccess.open(dir.path_join("synth.tapn"), FileAccess.WRITE)
	f.store_32(head_bytes.size())
	f.store_buffer(head_bytes)
	f.store_buffer(samples.to_byte_array())
	f.close()

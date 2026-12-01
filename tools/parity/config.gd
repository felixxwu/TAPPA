extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes config.json (the defaults plus the config after each catalogue car's apply_car) and catalogue.json for crates/parity/tests/config.rs; tools/export_config.gd reuses it to generate config/.

const GAME_CONFIG_PATH := "res://scripts/game_config.gd"
const TRACK := "res://tests/fixtures/test_track.tscn"
const CATALOGUES := ["cars", "engines", "weather", "regions", "tables"]


static func defaults() -> Dictionary:
	return ParityOut.convert_value(GameConfig.new().snapshot_values())


# A float written with just enough digits to read back as the same value: as a 32-bit float when it is one (0.7, not 0.699999988079071), else as the same double.
static func exact(v: float) -> String:
	if Vector2(v, 0.0).x == v:
		for digits in range(1, 20):
			var short := String.num(v, digits)
			if Vector2(short.to_float(), 0.0).x == v:
				return short if "." in short else short + ".0"
	var s := str(v)
	if s.to_float() == v:
		return s if "." in s or "e" in s else s + ".0"
	for decimals in range(1, 40):
		s = String.num(v, decimals)
		if s.to_float() == v:
			return s
	return s


# Rewrites the long float tokens in JSON text (from JSON.stringify) to their shortest exact form.
static func shorten(json: String) -> String:
	var out := ""
	var at := 0
	for m in RegEx.create_from_string("-?\\d+\\.\\d{9,}(?:e-?\\d+)?").search_all(json):
		out += json.substr(at, m.get_start() - at) + exact(m.get_string().to_float())
		at = m.get_end()
	return out + json.substr(at)


# `inline_tables` writes dictionaries as TOML `{ k = v }`, otherwise as JSON objects.
static func text(v: Variant, inline_tables: bool) -> String:
	if v is float:
		return exact(v)
	if v is Array:
		return "[%s]" % ", ".join(PackedStringArray((v as Array).map(func(i: Variant) -> String: return text(i, inline_tables))))
	if v is Dictionary:
		var parts := PackedStringArray()
		for k: String in v:
			parts.append(("%s = %s" if inline_tables else "%s: %s") % [JSON.stringify(k), text(v[k], inline_tables)])
		return ("{ %s }" if inline_tables else "{%s}") % ", ".join(parts)
	return JSON.stringify(v)


static func catalogue(name: String) -> Variant:
	if name == "tables":
		var axes := GameConfig.TIRE_SURFACE_AXES.map(func(a: Dictionary) -> String: return a["field"])
		return ParityOut.convert_value({"firing": EngineLibrary.FIRING, "tire_axes": axes})
	var lib: GDScript = load("res://scripts/%s.gd" % _file_of(name))
	return ParityOut.convert_value(lib.all())


static func _file_of(name: String) -> String:
	return {"cars": "car_library", "engines": "engine_library", "weather": "weather_library", "regions": "region_library"}[name]


static func after_apply_car() -> Dictionary:
	var tree := Engine.get_main_loop() as SceneTree
	var out := {}
	var config_node: Node = tree.root.get_node("Config")
	var cars: Array = CarLibrary.all()
	for i in cars.size():
		config_node.reset()
		var scene: Node = (load(TRACK) as PackedScene).instantiate()
		tree.root.add_child.call_deferred(scene)
		await tree.process_frame
		(scene.get_node("Car") as VehicleBody3D).apply_car(i)
		out[String(cars[i]["id"])] = ParityOut.convert_value(config_node.data.snapshot_values())
		scene.free()
	config_node.reset()
	return out


static func export(dir: String) -> void:
	_write(dir.path_join("config.json"), {"defaults": defaults(), "cars": await after_apply_car()})
	var cat := {}
	for name: String in CATALOGUES:
		cat[name] = catalogue(name)
	_write(dir.path_join("catalogue.json"), cat)


static func _write(path: String, data: Variant) -> void:
	var f := FileAccess.open(path, FileAccess.WRITE)
	f.store_string(text(data, false))
	f.close()


# The `# --- Group ---` banner each `var` in game_config.gd sits under; the TOML repeats them as comments.
static func groups() -> Dictionary:
	var out := {}
	var group := ""
	var banner := RegEx.create_from_string("^#+ ?-{2,} ?(.+?)(?: -+)? ?$")
	var decl := RegEx.create_from_string("^(?:@export )?var (\\w+)")
	for line in FileAccess.get_file_as_string(GAME_CONFIG_PATH).split("\n"):
		var b := banner.search(line)
		if b != null:
			group = b.get_string(1).strip_edges().split(". ")[0]
			continue
		var d := decl.search(line)
		if d != null:
			out[d.get_string(1)] = group
	return out


static func toml() -> String:
	var values := defaults()
	var by_name := groups()
	var lines := PackedStringArray(["# Generated from GameConfig.snapshot_values() by tools/export_config.gd; the config crate loads it.", ""])
	var last: Variant = null
	for key: String in values:
		var g: String = by_name.get(key, "")
		if g != last:
			last = g
			lines.append("")
			lines.append("# %s" % (g if g != "" else "General"))
		lines.append("%s = %s" % [key, text(values[key], true)])
	return "\n".join(lines) + "\n"

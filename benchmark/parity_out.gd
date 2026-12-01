class_name ParityOut
extends RefCounted
# Docs: features/rust-sim.md — update in the same change as this file.
# Records what the Rust drivetrain port needs from a Godot run: car_setup.json once, then one drive.jsonl row per Drivetrain.step.
# benchmark/level_replay.gd turns it on with --parity-out=<dir>; tools/parity/drive.gd runs that and crates/parity/tests/drive.rs reads the files.

const SETUP := "car_setup.json"
const DRIVE := "drive.jsonl"

static var errors := 0

var _dir: String
var _car: VehicleBody3D
var _view: Object
var _out: FileAccess
var _wrote_setup := false


func _init(dir: String, car: VehicleBody3D, view: Object) -> void:
	_dir = dir
	_car = car
	_view = view


func start() -> bool:
	_out = FileAccess.open(_dir.path_join(DRIVE), FileAccess.WRITE)
	if _out == null:
		push_error("ParityOut: can't write %s" % _dir.path_join(DRIVE))
		return false
	Drivetrain.on_step = _on_step
	return true


func stop() -> void:
	Drivetrain.on_step = Callable()
	if _out != null:
		_out.close()
		_out = null


# One JSON-safe value from anything the config or a wheel can hold. Types with no plain form are reported, never guessed at.
static func convert_value(v: Variant) -> Variant:
	match typeof(v):
		TYPE_NIL, TYPE_BOOL, TYPE_INT, TYPE_STRING:
			return v
		TYPE_FLOAT:
			if is_nan(v) or is_inf(v):
				return _unsupported(v)
			return v
		TYPE_STRING_NAME, TYPE_NODE_PATH:
			return str(v)
		TYPE_COLOR:
			return [v.r, v.g, v.b, v.a]
		TYPE_VECTOR2, TYPE_VECTOR2I:
			return [v.x, v.y]
		TYPE_VECTOR3, TYPE_VECTOR3I:
			return [v.x, v.y, v.z]
		TYPE_VECTOR4, TYPE_VECTOR4I, TYPE_QUATERNION:
			return [v.x, v.y, v.z, v.w]
		TYPE_BASIS:
			return [convert_value(v.x), convert_value(v.y), convert_value(v.z)]
		TYPE_TRANSFORM3D:
			return {"basis": convert_value(v.basis), "origin": convert_value(v.origin)}
		TYPE_ARRAY, TYPE_PACKED_BYTE_ARRAY, TYPE_PACKED_INT32_ARRAY, TYPE_PACKED_INT64_ARRAY, \
		TYPE_PACKED_FLOAT32_ARRAY, TYPE_PACKED_FLOAT64_ARRAY, TYPE_PACKED_STRING_ARRAY, \
		TYPE_PACKED_VECTOR2_ARRAY, TYPE_PACKED_VECTOR3_ARRAY, TYPE_PACKED_COLOR_ARRAY, TYPE_PACKED_VECTOR4_ARRAY:
			var out := []
			for item: Variant in v:
				out.append(convert_value(item))
			return out
		TYPE_DICTIONARY:
			var out := {}
			for k: Variant in v:
				out[str(k)] = convert_value(v[k])
			return out
		TYPE_OBJECT:
			if v is Resource:
				return (v as Resource).resource_path
	return _unsupported(v)


static func _unsupported(v: Variant) -> Variant:
	errors += 1
	push_error("ParityOut: no plain form for %s (type %d)" % [str(v), typeof(v)])
	return null


func _on_step(dt: Drivetrain, args: Array, before: Dictionary, after: Dictionary, forces: Array) -> void:
	if dt.car != _car:
		return
	if not _wrote_setup:
		_write_setup(dt)
		_wrote_setup = true
	var wheels := []
	var surface := []
	var tiles := []
	var t := _car.global_transform
	for wheel: VehicleWheel3D in dt.all_wheels:
		var live := wheel.is_in_contact()
		var cp := wheel.get_contact_point() if live else Vector3.ZERO
		wheels.append({"name": String(wheel.name), "in_contact": live, "cp": cp,
			"n": wheel.get_contact_normal() if live else Vector3.ZERO, "steering": wheel.steering})
		surface.append(dt.terrain.surface_at(cp.x, cp.z) if live and dt.terrain != null and dt.terrain.has_method("surface_at") else null)
		tiles.append(_tile_level(cp) if live else -1)
	var cfg: GameConfig = _car.config
	var row := {
		"tick": Engine.get_physics_frames(), "args": args,
		"chassis": {"basis": t.basis, "origin": t.origin, "lv": _car.linear_velocity, "av": _car.angular_velocity, "mass": _car.mass},
		"wheels": wheels, "surface": surface, "tile_levels": tiles,
		"live": {"weather": cfg.weather, "deep_snow_depth_m": cfg.deep_snow_depth_m, "global_grip_mult": cfg.global_grip_mult},
		"before": before, "after": after, "forces": forces,
	}
	_out.store_line(JSON.stringify(convert_value(row), "", true, true))


# The collision level (LevelStreamer.Level) of the tile under a point, or -1 when it has no collision body.
func _tile_level(p: Vector3) -> int:
	var streamer: Object = _view._streamer
	if streamer == null:
		return -1
	var ts: Object = streamer._tiles.get(streamer._tile_of(Vector2(p.x, p.z)))
	return int(ts.body_level) if ts != null and ts.body != null else -1


func _write_setup(dt: Drivetrain) -> void:
	var f := FileAccess.open(_dir.path_join(SETUP), FileAccess.WRITE)
	f.store_string(load("res://tools/parity/config.gd").shorten(JSON.stringify(convert_value(setup_of(dt)), "", true, true)))
	f.close()


# The car_setup.json content for the car `dt` drives: config, drive layout, weather grip, wheel hardpoints and properties, body and hull.
func setup_of(dt: Drivetrain) -> Dictionary:
	var cfg: GameConfig = _car.config
	var wheels := []
	for wheel: VehicleWheel3D in dt.all_wheels:
		var props := {}
		for p: Dictionary in ClassDB.class_get_property_list("VehicleWheel3D", true):
			if int(p["usage"]) & PROPERTY_USAGE_EDITOR:
				props[p["name"]] = wheel.get(p["name"])
		wheels.append({"name": String(wheel.name), "hardpoint": dt.hardpoints[wheel], "props": props})
	var weather_grip := {}
	for entry: Dictionary in WeatherLibrary.all():
		weather_grip[String(entry["id"])] = WeatherLibrary.grip_mult(cfg, String(entry["id"]))
	var shapes := []
	for s in _car.find_children("*", "CollisionShape3D", false):
		var shape: Shape3D = s.shape
		var d := {"class": shape.get_class(), "transform": s.transform}
		for key in ["size", "radius", "height", "points"]:
			if key in shape:
				d[key] = shape.get(key)
		shapes.append(d)
	var body := {
		"mass": _car.mass, "center_of_mass_mode": _car.center_of_mass_mode, "center_of_mass": _car.center_of_mass,
		"inverse_inertia": PhysicsServer3D.body_get_direct_state(_car.get_rid()).inverse_inertia,
		"linear_damp": _car.linear_damp, "angular_damp": _car.angular_damp,
		"linear_damp_mode": _car.linear_damp_mode, "angular_damp_mode": _car.angular_damp_mode,
		"collision_layer": _car.collision_layer, "collision_mask": _car.collision_mask, "shapes": shapes,
	}
	return {"config": cfg.snapshot_values(), "drive_mode": int(dt.drive_mode), "weather_grip": weather_grip,
		"wheels": wheels, "body": body}

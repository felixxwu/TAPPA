extends GutTest

var _scene: Node3D
var _car: VehicleBody3D
var _calls := []


func before_each() -> void:
	SceneTestHelpers.use_test_config()
	_scene = load("res://tests/fixtures/test_track.tscn").instantiate()
	add_child_autofree(_scene)
	_car = _scene.get_node("Car")
	for i in 30:
		await get_tree().physics_frame
	_calls.clear()


func after_each() -> void:
	Drivetrain.on_step = Callable()


func after_all() -> void:
	Config.reset()


func _record(dt: Drivetrain, args: Array, before: Dictionary, after: Dictionary, forces: Array) -> void:
	if dt == _car.drivetrain:
		_calls.append({"args": args, "before": before, "after": after, "forces": forces})


func test_hook_is_off_by_default() -> void:
	assert_false(Drivetrain.on_step.is_valid())


func test_hook_fires_once_per_step_with_five_args_and_both_snapshots() -> void:
	Drivetrain.on_step = _record
	_car.drivetrain.step(1.0 / 60.0, 0.5, 0.0, false, false)
	assert_eq(_calls.size(), 1)
	assert_eq((_calls[0]["args"] as Array).size(), 5)
	assert_eq(_calls[0]["args"][1], 0.5)
	assert_true(_calls[0]["before"].has("rear_omega"))
	assert_true(_calls[0]["after"].has("engine"))
	assert_eq((_calls[0]["forces"] as Array).size() % 2, 0, "a long and a lat force per live wheel")


func test_unset_hook_records_nothing() -> void:
	_car.drivetrain.step(1.0 / 60.0, 0.5, 0.0, false, false)
	assert_eq(_calls.size(), 0)


func test_convert_value_gives_plain_json_forms() -> void:
	assert_eq(ParityOut.convert_value(Vector3(1, 2, 3)), [1.0, 2.0, 3.0])
	assert_eq(ParityOut.convert_value(Vector2(1, 2)), [1.0, 2.0])
	assert_eq(ParityOut.convert_value(&"abc"), "abc")
	assert_eq(ParityOut.convert_value(Color(1, 0, 0, 1)), [1.0, 0.0, 0.0, 1.0])
	assert_eq(ParityOut.convert_value(Transform3D.IDENTITY)["origin"], [0.0, 0.0, 0.0])
	assert_eq(ParityOut.convert_value({"a": [Vector2.ONE]}), {"a": [[1.0, 1.0]]})
	assert_eq(ParityOut.convert_value(PackedFloat32Array([1.0, 2.0])), [1.0, 2.0])


func test_convert_value_reports_what_has_no_plain_form() -> void:
	var before := ParityOut.errors
	assert_null(ParityOut.convert_value(Callable()))
	assert_eq(ParityOut.errors, before + 1)
	ParityOut.errors = before
	assert_push_error("ParityOut: no plain form")

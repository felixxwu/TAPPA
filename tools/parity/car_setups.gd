extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes car_setups/<id>.json: the car_setup.json shape (config, wheels, body, hull) of every catalogue car after Car.apply_car, so Rust builds any car's physics from data.

const TRACK := "res://tests/fixtures/test_track.tscn"


static func export(dir: String) -> void:
	var out := dir.path_join("car_setups")
	DirAccess.make_dir_recursive_absolute(out)
	var tree := Engine.get_main_loop() as SceneTree
	var config_node: Node = tree.root.get_node("Config")
	var cars: Array = CarLibrary.all()
	for i in cars.size():
		config_node.reset()
		var scene: Node = (load(TRACK) as PackedScene).instantiate()
		tree.root.add_child.call_deferred(scene)
		await tree.process_frame
		var car := scene.get_node("Car") as VehicleBody3D
		car.apply_car(i)
		await tree.physics_frame
		var setup := ParityOut.new(out, car, null).setup_of(car.drivetrain)
		var f := FileAccess.open(out.path_join("%s.json" % cars[i]["id"]), FileAccess.WRITE)
		f.store_string(load("res://tools/parity/config.gd").shorten(JSON.stringify(ParityOut.convert_value(setup), "", true, true)))
		f.close()
		scene.free()
	config_node.reset()

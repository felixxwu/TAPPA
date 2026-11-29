extends RefCounted
# Docs: features/rust-game.md — update in the same change as this file.
# Writes build/parity/profile.jsonl: each tests/fixtures/saves/*.json loaded and saved back by the real Save autoload, for crates/parity/tests/save_round_trip.rs.

const CarFixtures = preload("res://tests/headless/car_fixtures.gd")
const SaveTestHelpers = preload("res://tests/headless/save_test_helpers.gd")
const PATH := "user://parity_profile.json"
const FIXTURES := "res://tests/fixtures/saves/"


static func export(dir: String) -> void:
	CarFixtures.install()
	var save: Node = (Engine.get_main_loop() as SceneTree).root.get_node("/root/Save")
	var f := FileAccess.open(dir.path_join("profile.jsonl"), FileAccess.WRITE)
	for name in ["full.json", "minimal.json", "odd_numbers.json"]:
		var text := FileAccess.get_file_as_string(FIXTURES + name)
		SaveTestHelpers.redirect(PATH)
		var w := FileAccess.open(PATH, FileAccess.WRITE)
		w.store_string(text)
		w.close()
		save.load_or_new()
		save.save_now()
		var out := FileAccess.get_file_as_string(PATH)
		f.store_line(JSON.stringify({"fixture": name, "input": text, "output": out}))
	f.close()
	SaveTestHelpers.cleanup(PATH)
	CarFixtures.restore()

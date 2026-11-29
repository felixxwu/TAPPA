extends RefCounted
# Docs: features/rust-sim.md — update in the same change as this file.
# Writes car_setup.json and drive.jsonl: a child Godot runs the hand drive freely with ParityOut recording every drivetrain step.

const RECORDING := "res://benchmark/runs/hafren_free.rec"
const SEED := "--seed=90210"


static func export(dir: String) -> void:
	var cfg := ProjectSettings.globalize_path("res://override.cfg")
	if FileAccess.file_exists(cfg):
		printerr("parity drive: override.cfg already exists; move it away first")
		return
	FileAccess.open(cfg, FileAccess.WRITE).store_string("[physics]\n3d/run_on_separate_thread=false\n")
	var output := []
	var code := OS.execute(OS.get_executable_path(), ["--headless", "--fixed-fps", "60", "--path",
		ProjectSettings.globalize_path("res://"), "res://benchmark/level_replay.tscn", "--", "--replay=" + RECORDING,
		"--free", "--full", "--golden", SEED, "--parity-out=" + dir], output, true)
	DirAccess.remove_absolute(cfg)
	var text := "".join(output)
	var missing := not FileAccess.file_exists(dir.path_join(ParityOut.SETUP)) or not FileAccess.file_exists(dir.path_join(ParityOut.DRIVE))
	if code != 0 or missing or text.contains("ParityOut:"):
		printerr("parity drive: replay failed (exit %d): %s" % [code, text.right(2000)])

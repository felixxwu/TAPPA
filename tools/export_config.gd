extends SceneTree
# Docs: features/rust-game.md — update in the same change as this file.
# One-time generator: writes config/game.toml and config/catalogue/*.json from the live GameConfig and libraries.
# Run: godot --headless --path . --script res://tools/export_config.gd

func _initialize() -> void:
	var exporter: GDScript = load("res://tools/parity/config.gd")
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path("res://config/catalogue"))
	var f := FileAccess.open("res://config/game.toml", FileAccess.WRITE)
	f.store_string(exporter.toml())
	f.close()
	for name: String in exporter.CATALOGUES:
		var c := FileAccess.open("res://config/catalogue/%s.json" % name, FileAccess.WRITE)
		c.store_string(exporter.text(exporter.catalogue(name), false))
		c.close()
	quit(0)

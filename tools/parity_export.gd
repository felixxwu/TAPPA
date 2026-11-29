extends Node
# Dispatcher for Godot's side of the Phase 4 parity data: each exporter is tools/parity/<name>.gd with `static func export(dir)`.
# Run: godot --headless --path . res://tools/parity_export.tscn -- --only=<name>[,<name>...] [--out=build/parity]


static func module_path(name: String) -> String:
	return "res://tools/parity/%s.gd" % name


static func is_known(name: String) -> bool:
	return not name.is_empty() and name.is_valid_filename() and FileAccess.file_exists(module_path(name))


func _ready() -> void:
	var out_dir := "res://build/parity"
	var only := PackedStringArray()
	for a in OS.get_cmdline_user_args():
		var kv := a.split("=", true, 1)
		if kv.size() < 2:
			continue
		if kv[0] == "--out":
			out_dir = kv[1]
		elif kv[0] == "--only":
			only = kv[1].split(",", false)
	if only.is_empty():
		push_error("parity_export: --only=<name> is required")
		get_tree().quit(1)
		return
	for name in only:
		if not is_known(name):
			push_error("parity_export: unknown exporter '%s' (no %s)" % [name, module_path(name)])
			get_tree().quit(1)
			return
	var dir := out_dir if out_dir.is_absolute_path() and not out_dir.begins_with("res://") else ProjectSettings.globalize_path(out_dir)
	DirAccess.make_dir_recursive_absolute(dir)
	for name in only:
		await load(module_path(name)).export(dir)
	get_tree().quit(0)

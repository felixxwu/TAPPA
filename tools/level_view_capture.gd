extends Node
# Verification aid: boot level_view.tscn on the dev level and photograph it.
# Default: chase camera after the car settles, plus a high three-quarter view
# (user://level_view_capture_<n>.png). Run:
#
#   godot --path . res://tools/level_view_capture.tscn
#
# Photo-match mode (env vars): CAP_POSES="x,z,tx,tz;..." renders an eye-height camera (CAP_EYE m above the
# ground, CAP_FOV vertical degrees; CAP_LEVEL overrides the level file) at each x,z looking at tx,tz, into CAP_OUT/<n>.png.
# Camera-path mode: CAP_CAMERA=<camera_path.tapn> CAP_TICKS=0,600,... places the camera (all 15 floats: transform, fov, near, far)
# and the car exactly as the recording had them at each tick, with the intro dialogue and spectators dismissed.
# CAP_SPAWN="road,node[,face]" parks the car on that road node instead of GameConfig.level_spawn.

func _ready() -> void:
	get_window().size = Vector2i(1280, 720)
	Save.save_disabled = true
	if OS.get_environment("CAP_LEVEL") != "":
		Config.data.level_path = OS.get_environment("CAP_LEVEL")
	if OS.get_environment("CAP_SPAWN") != "":
		var pick := OS.get_environment("CAP_SPAWN").split(",")
		Config.data.level_spawn_teleport = ""
		Config.data.level_spawn = Vector3i(int(pick[0]), int(pick[1]), int(pick[2]) if pick.size() > 2 else -1)
	var world := (load("res://level_view.tscn") as PackedScene).instantiate()
	add_child(world)
	await (world.get_node("Level") as LevelView).loaded
	for _i in 240:
		await get_tree().process_frame
	if OS.get_environment("CAP_CAMERA") != "":
		await _camera_path(world, OS.get_environment("CAP_CAMERA"), OS.get_environment("CAP_TICKS"))
		get_tree().quit()
		return
	var poses := OS.get_environment("CAP_POSES")
	if not poses.is_empty():
		await _photo_match(world, poses)
		get_tree().quit()
		return
	get_viewport().get_texture().get_image().save_png("user://level_view_capture_0.png")
	var car: Node3D = world.get_node("Car")
	var cam := Camera3D.new()
	world.add_child(cam)
	var eye := car.global_position + car.global_basis.z * 25.0 + Vector3(12, 12, 0)
	cam.global_transform = Transform3D(Basis.looking_at(car.global_position - car.global_basis.z * 30.0 - eye), eye)
	cam.fov = 70.0
	cam.make_current()
	for _i in 30:
		await get_tree().process_frame
	get_viewport().get_texture().get_image().save_png("user://level_view_capture_1.png")
	get_tree().quit()


func _photo_match(world: Node, poses: String) -> void:
	var level: LevelView = world.get_node("Level")
	var out := OS.get_environment("CAP_OUT")
	var eye_h := float(OS.get_environment("CAP_EYE")) if OS.get_environment("CAP_EYE") != "" else 2.0
	var fov := float(OS.get_environment("CAP_FOV")) if OS.get_environment("CAP_FOV") != "" else 66.0
	world.get_node("Car").visible = false
	world.get_node("HUD").visible = false
	var cam := Camera3D.new()
	world.add_child(cam)
	cam.fov = fov
	cam.far = 800.0
	cam.make_current()
	level._streamer.focus = cam  # the ground streams its detail around the camera, not the far-off car
	var n := 0
	for p in poses.split(";"):
		var v := p.split(",")
		var eye := Vector3(float(v[0]), 0, float(v[1]))
		eye.y = level.height_at(eye.x, eye.z) + eye_h
		var tgt := Vector3(float(v[2]), eye.y - (float(v[5]) if v.size() > 5 else 1.0), float(v[3]))
		cam.global_transform = Transform3D(Basis.looking_at(tgt - eye), eye)
		for _i in 120:
			await get_tree().process_frame
		get_viewport().get_texture().get_image().save_png("%s/%s.png" % [out, v[4] if v.size() > 4 else str(n)])
		n += 1


# camera_path.tapn: u32 header length, JSON header, then each section as u32 raw size + zstd bytes.
func _path_section(file: PackedByteArray, name: String) -> PackedFloat32Array:
	var header_len := file.decode_u32(0)
	var header: Dictionary = JSON.parse_string(file.slice(4, 4 + header_len).get_string_from_utf8())
	var at := 4 + header_len
	for s: Dictionary in header["sections"]:
		var n := int(s["bytes"])
		if s["name"] == name:
			var raw := file.slice(at + 4, at + n).decompress(file.decode_u32(at), FileAccess.COMPRESSION_ZSTD)
			return raw.to_float32_array()
		at += n
	return PackedFloat32Array()


func _camera_path(world: Node, path: String, ticks: String) -> void:
	var file := FileAccess.get_file_as_bytes(path)
	var cams := _path_section(file, "camera")
	var cars := _path_section(file, "car")
	var out := OS.get_environment("CAP_OUT")
	var level: LevelView = world.get_node("Level")
	world.get_node("HUD").visible = false
	for dialogue in world.find_children("*", "NpcDialogue", true, false):
		dialogue.queue_free()
	if level._spectators != null:
		level._spectators.visible = false
	var car := world.get_node("Car") as Node3D
	if "freeze" in car:
		car.freeze = true
	var cam := Camera3D.new()
	world.add_child(cam)
	cam.make_current()
	level._streamer.focus = cam
	var n := 0
	for t in ticks.split(","):
		var tick := mini(int(t), cams.size() / 15 - 1)
		var c := cams.slice(tick * 15, tick * 15 + 15)
		var k := cars.slice(tick * 12, tick * 12 + 12)
		cam.global_transform = Transform3D(Basis(Vector3(c[0], c[1], c[2]), Vector3(c[3], c[4], c[5]), Vector3(c[6], c[7], c[8])), Vector3(c[9], c[10], c[11]))
		cam.fov = c[12]
		cam.near = c[13]
		cam.far = c[14]
		car.global_transform = Transform3D(Basis(Vector3(k[0], k[1], k[2]), Vector3(k[3], k[4], k[5]), Vector3(k[6], k[7], k[8])), Vector3(k[9], k[10], k[11]))
		for _i in 120:
			await get_tree().process_frame
		get_viewport().get_texture().get_image().save_png("%s/%d.png" % [out, n])
		n += 1

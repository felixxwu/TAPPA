extends SceneTree
# Writes the overcast panorama that level_view.tscn's sky_tex NoiseTexture2D renders, as textures/sky_overcast.png for the Rust renderer. Run: godot --headless --path . -s tools/bake_sky.gd

func _init() -> void:
	var root := (load("res://level_view.tscn") as PackedScene).instantiate()
	var we := root.get_node("WorldEnvironment") as WorldEnvironment
	var tex := (we.environment.sky.sky_material as PanoramaSkyMaterial).panorama as NoiseTexture2D
	if tex.get_image() == null:
		await tex.changed
	tex.get_image().save_png("res://textures/sky_overcast.png")
	root.free()
	quit()

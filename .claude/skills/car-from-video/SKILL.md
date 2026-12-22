---
name: car-from-video
description: Walk the user through making a game car body from a video of the real car. The user sources the video and hand-models the low-poly mesh in Blender over a Gaussian splat; Claude runs frame extraction, camera solving, splat training and the final texturing from the source frames. Use when the user wants to add or redo a car body from video or a splat. Self-improving: every problem is logged in LOG.md and this file is updated.
---

# car-from-video

Video → frames → camera poses → Gaussian splat (a Blender guide, no mesh extracted) → user models a low-poly body over it → texture from the source frames → game glb.

Details, gotchas and the reasons for each step: [features/car-scanning.md](../../../features/car-scanning.md). `<work>` is the work dir, e.g. `/tmp/splat-<car>`; skip any stage whose output exists. `$BLENDER` is `/Applications/Blender.app/Contents/MacOS/Blender`; set it in each shell.

## Rules

1. Read [LOG.md](LOG.md) first. Log each problem, workaround or user correction (date, car, phase, symptom, cause, fix), and fix this file or the script in the same turn. A one-off fix goes in the entry only.
2. End every run with a LOG entry, even "run OK" with frames, training time and quality.
3. Ask the user only for the phase 1 and phase 3 items and the car's real length in metres.
4. Run long scripts with `run_in_background` and stop any that runs far past its expected time; one went on for hours. macOS has no `timeout` unless coreutils is installed.

## Phase 1: the user sources the video

1. Ask for one continuous walk-around of one car, overcast, 1080p+, not stabilised, with a higher pass for the roof.
2. Check it: `ffprobe -v error -select_streams v:0 -show_entries stream=width,height,avg_frame_rate,nb_frames -show_entries format=duration <video>`
3. Look at it: `ffmpeg -i <video> -vf fps=1/4 -frames:v 6 <work>/look_%02d.jpg`, then read the JPEGs.
4. Record the source URL and licence in `blender/<car>/SOURCE.md`.

## Phase 2: reconstruction (Claude)

5. Frames: `ffmpeg -i <video> -vf fps=<n> <work>/frames/%05d.jpg` (for a short clip keep every frame; for a long or cut video about 5 fps of the exterior shots, 200–300 frames, with the shot number first in the name).
6. Pairs: `<work>/pairs.txt`, each frame with the next 10, one `name_a name_b` per line. Between shots, pair only frames that show the same side of the car: matching everything confuses the front and rear wheels and the two ends of the car.
7. Features: `colmap feature_extractor --image_path <work>/frames --database_path <work>/colmap/database.db --ImageReader.camera_model OPENCV --ImageReader.single_camera 1 --FeatureExtraction.max_image_size 1920 --SiftExtraction.max_num_features 4096`
8. Match: `colmap matches_importer --database_path <work>/colmap/database.db --match_list_path <work>/pairs.txt --match_type pairs --SiftMatching.cpu_brute_force_matcher 1`
9. Map: `colmap mapper --image_path <work>/frames --database_path <work>/colmap/database.db --output_path <work>/colmap/sparse`. Plot the points and cameras from above before training: they must form one car with the right wheelbase. A low reprojection error does not prove it. For a wrong or split model see "Checking the cameras" in features/car-scanning.md.
10. Undistort: `colmap image_undistorter --image_path <work>/frames --input_path <work>/colmap/sparse/0 --output_path <work>/colmap/undist --output_type COLMAP`, and the masks (hand-made, black over overlays, named like the frames) the same way into `colmap/mask_undist/`, then `ln -s ../mask_undist/images <work>/colmap/undist/masks`.
11. Train: `brush_app <work>/colmap/undist --max-resolution 1280 --total-steps 7000 --growth-stop-iter 4500 --export-every 7000` (about 4 min, enough to model over; the texture comes from the full-size frames); keep the exported `.ply`.
12. Normalise: `python3 tools/car_splat/car_space.py <splat.ply> <work>/colmap/sparse/0 --length <m> --front-frame <frame> -o <work>/car_space.json`, then `python3 tools/car_splat/colmap_to_poses.py <work>/colmap/undist/sparse <work>/car_space.json <work>/poses.json`.
13. Crop: `python3 tools/car_splat/crop_splat.py <splat.ply> <work>/car_space.json -o <work>/cropped.ply`.
14. Scene: `/Applications/Blender.app/Contents/MacOS/Blender -b --python tools/car_splat/model_scene.py -- <work>/cropped.ply -o <work>/model.blend --length <m> --width <m> --wheelbase <m> --track <m> --wheel-radius <m>`; check the wheel centres against the spec on both sides (a difference between left and right means the car is turned; correct `car_space.json` before the user models). It will not overwrite an existing `.blend`.

## Phase 3: the user models the body

15. Hand over: model over the splat without moving it; a few hundred to ~1000 triangles; no faces on x = 0 (Mirror with Clipping and Merge); model the arches into the side panel outline around the `Arch_*` guide circles, and don't cut them afterwards; identity transform; save into `model.blend` and name the body object.

## Phase 4: texturing and export (Claude)

16. Wheel: `python3 tools/car_splat/wheel_texture.py --poses <work>/poses.json --frames <work>/colmap/undist/images --hub=<x,y,z> --template blender/mx5/wheel.png -o blender/<car>/wheel.png`; count the spokes by eye and pass `--spokes`.
17. Texture: `$BLENDER -b <work>/model.blend --python tools/car_splat/texture_frames.py -- <work>/tex --body <object> --poses <work>/poses.json --frames <work>/colmap/undist/images --masks <work>/colmap/mask_undist/images --skip-frames 660-720 --wheelbase <m> --track <m> --wheel-radius <m>`
18. Read the `COVERAGE` and `TOP PANEL` lines and the preview renders. All bodywork colour comes from the video: never paint a panel a flat colour. If a panel looks bad, skip its frame with `--skip-frames` to try another; if none is good, leave it and tell the user, who edits it by hand. Only blank the number plates and darken arch linings. Log what changed, then show the user the textured car with its wheels in Blender.
19. Export: `$BLENDER -b <work>/tex/car_body.blend --python tools/car_splat/export.py -- <work>/tex blender/<car> <car>`; check in game with `cargo run --release -p app --bin viewer -- --game-shot=300 --car=<id> --cam=side`.
20. Lamps and exhaust: add the car's `lamp_offsets` and `exhaust_offsets` in `config/game.toml` and a kit in `config/catalogue/aero_kits.json`, or it drives without lamps; check them with `--game-shot=300 --car=<id> --cam=three_quarter`.
21. Update [features/car-scanning.md](../../../features/car-scanning.md) with anything new. Re-read this file and cut any step that no longer matches what was done.

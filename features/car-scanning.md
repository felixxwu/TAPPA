# Car Scanning (video → game body)

**Source:** `tools/car_splat/`: `car_space.py`, `colmap_to_poses.py`, `crop_splat.py`, `model_scene.py`, `texture_frames.py` (with `texturing.py` for the bake and fills, and `cameras.py` for the projection), `wheel_texture.py`, `export.py`

**Tests:** `tools/tests/car_splat_*.py` (run each with `python3`; needs numpy and Pillow). The bodies themselves are checked by eye.

The procedure is `.claude/skills/car-from-video/SKILL.md`; this file holds the details, and `.claude/skills/car-from-video/LOG.md` holds each run. The splat is only a visual guide: no mesh is extracted, the user models over it, and the colour comes from the source frames. The first run was the 2013 Toyota Yaris 5-door (2026-12-21/22). The Yaris's body and wheel textures were later redone from a second video over the unchanged mesh (LOG.md, 2026-12-25). The Clio II three-door ("Rondel Cleo", `blender/clio/`) came from a 720p phone clip.

The MX-5 and F-150 bodies came from an older Apple Object Capture pipeline, `tools/car_scan/`, since deleted; `git log --all -- tools/car_scan` finds it.

**Video.** A 24 s, 30 fps 4K clip gave 720 frames, and all 720 registered. For a short clip, extract every frame rather than a 300–800 sample. Check the end of the clip for the camera going into the cabin, drop those frames everywhere, and pass them to texturing with `--skip-frames`. Dealer overlays (text, logos, prices) need masks, black = ignore. An eye-level-only orbit leaves the roof untexturable, so prefer a video with a higher pass. Record the source and licence in `blender/<car>/SOURCE.md`.

**COLMAP 4.2.1** (Homebrew, CPU only). Use one OPENCV camera for the whole clip.

```
colmap feature_extractor --image_path <work>/frames --database_path <work>/colmap/database.db --ImageReader.camera_model OPENCV --ImageReader.single_camera 1 --FeatureExtraction.max_image_size 1920 --SiftExtraction.max_num_features 4096
colmap matches_importer --database_path <work>/colmap/database.db --match_list_path <work>/pairs.txt --match_type pairs --SiftMatching.cpu_brute_force_matcher 1
colmap mapper --image_path <work>/frames --database_path <work>/colmap/database.db --output_path <work>/colmap/sparse
colmap image_undistorter --image_path <work>/frames --input_path <work>/colmap/sparse/0 --output_path <work>/colmap/undist --output_type COLMAP
```

- `pairs.txt` pairs each frame with the next 10 (one `name_a name_b` per line). `sequential_matcher` and `matches_importer` without the brute-force flag abort in faiss on this build.
- Extra loop-closure pairs changed nothing on the Yaris's single shot. The extraction settings above took about 1 h 45 min for its 720 frames; 200–300 frames take about 10 min.
- COLMAP 4.2.1 names the size option `--FeatureExtraction.max_image_size`; older versions had it under `SiftExtraction`.

**Checking the cameras.** A car looks alike from both ends and its wheels are identical, so COLMAP can match the wrong ones and still report every frame registered and a low error (0.64 px on an A6 solve whose rear sat a wheelbase out of place). Plot the points and cameras from above before training.

- Between shots, pair only frames that show the same side of the car, and drop wheel close-ups from those pairs.
- If the model splits, join the parts on something fixed to the ground. The A6's halves were aligned on a yellow triangle painted on the car park: level both to their ground planes, match the triangle's corners, then refine on its points. Write the joined poses as a text model and run `colmap point_triangulator` on it. Do not follow with `bundle_adjuster` when few points link the parts: it moved the A6's rear by 12 cm.
- Draw spec-sized wheels over a few frames from every side with the final poses. They should cover the real ones.

- No script makes the masks: write one image per frame, with the frame's own file name, black over the overlays and white elsewhere.
- Undistort the masks the same way into `colmap/mask_undist/`. Masks must be the undistorted size; the full-size originals don't line up.
- A mask generator that flags stray green pixels over-masks. Mask only the overlays.

**Splat training: Brush 0.3.0** (`brush_app`, GitHub release, aarch64, Metal). Put the undistorted masks in `masks/` inside the dataset directory, with the same file stems as `images/` (`ln -s ../mask_undist/images <work>/colmap/undist/masks`); Brush reads them with no flag.

```
brush_app <work>/colmap/undist --max-resolution 2560 --total-steps 30000 --export-every 5000
```

This peaked at about 6 GB and took about 75 min. Splat growth stops at 15k steps by default. The splat is only a modelling guide, so `--max-resolution 1280 --total-steps 7000 --growth-stop-iter 4500 --export-every 7000` is enough: 4 min for the A6's 297 frames.

**Car space.** `car_space.py` straightens and scales the trained splat into car space and writes `car_space.json`:

```
python3 tools/car_splat/car_space.py <splat.ply> <work>/colmap/sparse/0 --length <m> --front-frame <frame> [--wheelbase <m>] -o <work>/car_space.json
```

- `--length` is the published length in metres. `--front-frame` is required (a frame showing the front, e.g. `00274`): it is the only way the nose is set.
- `--wheelbase` is optional; it warns if the measured wheelbase is more than 5% off.
- Up comes from a ground-plane fit (0.6° from the camera-orbit plane on the Yaris). The floor is the lowest well-filled layer of splats near the car, not the fullest: a polished floor has fewer solid splats than the bodywork. The axles are the centres of the low side splats within a tyre radius of the densest spot, not guessed as a share of the length (a 12% guess gave the wrong wheelbase).
- Car space is metres, +Z up, +Y nose, x = 0 at the centre, ground at z = 0, origin mid-axle.
- The scale matches `--length` to the car's 0.1–99.9% extent. The Yaris was modelled when this was 1–99%, which cut off real bodywork and made the car too big: it measured a 2.62 m wheelbase and 1.727 m width against 2.51 m and 1.695 m. The same splat now gives 2.536 m and 1.685 m. The Yaris keeps its first `car_space.json`, because the body was modelled over it.
- On that first fit the wheelbase was 2.6–2.64 m, so the length was not forced to the published one. The user chose the splat's own axles (`wheelbase` 2.64 in `cars.json`); the length is recorded in `notes`.
- The nose starts along the car's longest axis, which leans when one side has more splats, then `straighten` turns it (up to 6°) until the left and right sides mirror each other best. The A6 leaned 1.7° by its four wheel centres; the script now turns it 1.8° and measures a 2.921 m wheelbase (spec 2.924) instead of 2.837 m. The notes in `car_space.json` give the turn. Still compare the left and right wheel centres before the user models: a one-sided scan has little to mirror.
- Convert the poses: `python3 tools/car_splat/colmap_to_poses.py <work>/colmap/undist/sparse <work>/car_space.json <work>/poses.json`. It needs the undistorted model and refuses the OPENCV one in `sparse/0`.

**Crop the splat.** `crop_splat.py` keeps a box around the car, `--margin` metres (default 0.1), with ground discs under each tyre (`--disc-radius`, default 0.35 m) and opacity ≥ `--min-opacity` (0.05). It transforms positions, rotations, scales and SH degrees 1–3 with the car:

```
python3 tools/car_splat/crop_splat.py <splat.ply> <work>/car_space.json -o <work>/cropped.ply [--hubs x1 y1 x2 y2 x3 y3 x4 y4]
```

`--hubs` takes the four tyre centres in car space; they are measured from the car if omitted, and it stops if a corner has no low splats. Splats up to about 10 cm apart count as one car (`MAX_GAP_IN_CAR`), close to what `car_space.py` joins: at 5 cm the A6's 7000-step splat lost its rear right wheel and the crop stopped. Splat properties are looked up by name, because Brush writes them in alphabetical order (`f_rest_1`, `f_rest_10`, …). Never subsample at random: about 200k splats pans smoothly.

**Modelling scene.** `model_scene.py` builds `<work>/model.blend` from the cropped splat: a locked splat at identity, an empty `Body` collection, and a `Guides` outline of the car's length and width. With `--wheelbase`, `--track` and `--wheel-radius` (all three or none) it also adds `Arch_FL`, `Arch_FR`, `Arch_RL` and `Arch_RR` circles, one per hub, in the YZ plane at the tyre centre with radius the tyre radius + 35 mm, 24 segments. It adds no cameras or photo backgrounds.

```
/Applications/Blender.app/Contents/MacOS/Blender -b --python tools/car_splat/model_scene.py -- <work>/cropped.ply -o <work>/model.blend --length <m> --width <m> --wheelbase <m> --track <m> --wheel-radius <m>
```

**Blender (KIRI 3DGS Render 5.1.0 on Blender 5.2).** The script loads the add-on from the path set at the top of `model_scene.py`.

- Use Render mode. Edit mode shows points only. Background or headless renders come out blank.
- Faces mode fails (missing node group `KIRI_3DGS_Render_To_Faces_GN`).
- There is no opacity slider. Set the Multiply input of the "3DGS Shader" group in the splat material, and use HQ Mode (Blended Alpha) for smooth transparency.
- Never use "Rotate Active To Blender Axes". An identity import of the car-space PLY lands in place.

**Modelling the body** (the user's part):

- No faces on x = 0. `texture_frames.py` warns when there are some (`faces lie on the x=0 centre plane`); a cap face there doubles and leaves a seam. Model one half, arches included, then use Mirror with Clipping and Merge.
- Model the arches into the side panel outline around the `Arch_*` guide circles, and don't cut them afterwards: cutting left slivers and flaps on the Yaris. The opening is the tyre radius + 35 mm, with no lining or inner wall; the tyres show through it. A lined arch works too (the A6 has one), but the bake paints the real wheels onto the lining, so darken it afterwards.
- `texture_frames.py` warns, `N faces inside the FL tyre`, for body faces in each tyre's space (tyre radius + 15 mm, `--wheel-width` 0.2 m wide). Pass the same `--wheelbase`, `--track` and `--wheel-radius` to get it.
- Keep the object transform at identity; normals outward; no UVs needed.
- Put the body in the `Body` collection. Don't model wheels.

**Texturing.** `texture_frames.py` runs inside Blender. The low-poly body is its own occluder, filled by `dense_surface` with a point every 1.5 cm: with only a few points per triangle, half of the Yaris's hidden surface took the colour of whatever was in front.

```
$BLENDER -b <work>/model.blend --python tools/car_splat/texture_frames.py -- <work>/tex --body <object> --poses <work>/poses.json --frames <work>/colmap/undist/images --masks <work>/colmap/mask_undist/images --skip-frames 660-720 --wheelbase <m> --track <m> --wheel-radius <m>
```

- Every panel is coloured from the video; nothing is painted flat, and what the video shows badly is left for the user to edit by hand.
- Sides: weighted median across views (`--combine median`), blur drop 15% (`--blur-drop`), mirror fill for poorly seen texels (`--poor-weight 0.5`).
- Bonnet, roof, glass and boot (`top_panels`: up-facing faces joined without a sharp crease) mirror the sky, and the reflections move with the camera. `sample_panels` treats them in two ways. Paint takes the median of every frame that sees the whole flat part, which averages the reflections away. Glass would ghost that way, so it takes the best frame (sees most, most squarely, least white glare) and the median of those shot within `--top-spread` (0.15 m) of it.
- Glass is told from paint by its grey colour (`glass_saturation`), so a silver, white or black car's paint is treated like glass: check it by eye.
- The `TOP PANEL` lines give the share treated as paint and the best frames: pass a bad one to `--skip-frames` to get the next best.
- Faces whose material name starts with `Glass` become dark glass.
- `--no-plate` is for a car with no rear number plate: otherwise the whitest plate-sized patch on the rear is blanked, which would be the Viper's white stripes.
- Mask the wheels out of the frames too (black over each tyre, drawn from the poses and hubs), or tyre colour bleeds onto the arches.
- The arches must already be modelled; nothing cuts them.
- The bake prints one `COVERAGE` line with exclusive buckets (each texel counted once; empty atlas is left out). The first Yaris video saw about 42% of the body; the rest is filler.
- The roof, bonnet and boot are seen only at shallow angles from an eye-level orbit. The roof is the weakest: a camera no higher than the roof smears it (the A6's front half shows a stretched windscreen edge). Leave it as the video shows it and tell the user which panels need hand editing. Blank the number plates and darken lined arches, which only ever show the wheels in front of them. Painting in Blender only changes the image packed in that `.blend` until it is saved with Image > Save; the export must use the `.blend` or PNG that holds the edit (on the Yaris, the edit lived in the image packed in `yaris_with_wheels2.blend`).
- A posed frame that isn't in `--frames` is left out with a `WARNING: N of M posed frames are missing`: extract the frames again before trusting the colour.
- Tests: `python3 -m unittest -v tools/tests/car_splat_texture_frames.py`.

**Wheels.** Every car shares one tyre mesh. Each car needs its `cars.json` fields (`wheel_radius`, `wheel_width_front`, `wheel_width_rear`, `track`, `wheelbase`, `body`, `wheel_texture`) and `blender/<car>/wheel.png`, 128×128 like the MX-5's (rim radius 49 px, near-black rubber outside). Yaris hubs measured on the splat: front y 1.33–1.34, rear y −1.32, z ≈ 0.30, track ≈ 1.49.

`wheel_texture.py` rectifies a head-on wheel from a frame with a homography built from the poses, symmetrises it and writes the PNG:

```
python3 tools/car_splat/wheel_texture.py --poses <work>/poses.json --frames <work>/colmap/undist/images --hub=<x,y,z> --template blender/mx5/wheel.png -o blender/<car>/wheel.png [--frame <name>] [--spokes N] [--radius 0.30]
```

- `--hub` must use the equals sign, because the value starts with a minus (`--hub=-0.8,1.3,0.3`).
- Auto detection confused 8 and 9 spokes. Count them by eye on the frame and pass `--spokes`. The first symmetry error it prints is lowest for the right count (52 for 8 against 59 for 9 on a Yaris wheel).
- `--template` is a 128px RGBA wheel that supplies the tyre and alpha. `--frame` overrides the auto-picked frame; `--radius` is the disc radius around the tyre edge.
- The rectified wheel is not rotationally symmetric and wobbles when spun. The symmetrise step centres the rim at (64, 64), makes it N-fold symmetric and radially symmetric, and should leave it near-identical after a rotation of 360/N. The exact method is provisional until the user settles it.

**Export and into the game.** The Yaris went in as follows; the export method was not recorded in the first run.

- `blender/yaris/` holds `yaris.glb`, `yaris.blend`, `yaris_car_body_texture.png` and `wheel.png`, listed in `assets.json`.
- Export: `$BLENDER -b <work>/tex/car_body.blend --python tools/car_splat/export.py -- <work>/tex blender/<car> <car>`. `texture_frames.py` writes `car_body.blend`, `car_body.glb` and `car_body_texture.png` into its out dir. `export.py` expects a .blend with a `car_body` object and a `car_body_texture` image. The glb embeds the texture, and `crates/import/src/scene.rs` names embedded images `<file stem>_<image name>.png`, giving `<car>_car_body_texture.png`. The game reads that PNG from `blender/<car>/`, and `export.py` does not write it: copy `<work>/tex/car_body_texture.png` there after every export.

- `cars.json`: every field is required. `max_hp` is damage hit points, not engine power (power comes from `engine`). `body` is `[width, hull height, length]`, with the hull height about 0.5 by convention.
- `car.json`: the body node is named `<Car>Body` (`YarisBody`), and its `xf` rotates it, because the game's nose is +X and car space's is +Y. Copy the mx5 or f150 node. The game picks a car's body as the top-level node ending in `Body` whose lower-cased name contains the car's `cars.json` id (`body_node` in `crates/app/src/viewer/load.rs`). The node sits at minus the car's settled ride height (wheel radius + axle travel − mount height − suspension sag), since the exported body's origin is on the ground. See [rendering.md](rendering.md) (Authored body models).
- Preview: `cargo run --release -p app --bin viewer -- --game-shot=300 --car=<id> --cam=side`.
- The settled height can be worked out: node y = -0.1 − `suspension_travel` + `ride_mm`/1000 − `wheel_radius`, with `ride_mm` from the `STAT` line of `--wheel-scene=rest` (-0.553 for the Viper).
- To see the aero kit on the car, set `model` to `<id>+aero` in a `state-<tick>.json` that `--game-shot` wrote and draw it with `--state=`.
- Check the node height with `--game-shot=0 --car=<id> --wheel-scene=rest` and look at the arch over the tyre: the formula's inputs are easy to get wrong, and the Clio needed -0.56 where copying the closest car gave -0.47.
- MacPherson mounts copied from another car fail `suspension_handling.rs` when the track differs. The Clio's front mounts were refitted by a numerical search over `lower`, `strut_top` and `link` until every wheel matched its curves.
- Fit the new car's `ghost_effort` with `cargo run --release -p bake --example run_balance` and copy only its own value.

**Lamps and exhaust.** A new car needs `lamp_offsets` (`head` and `tail` pairs) and `exhaust_offsets` in `config/game.toml`, and a kit in `config/catalogue/aero_kits.json` (copied from the closest car's and scaled to the body), or it drives without lamps. Both are in the game frame: metres, -Z forward, +Y up, -X left, origin at the car centre. From the exported glb, game = (glb.z, glb.y - offset, -glb.x), where offset is the `YarisBody` `xf` y translation in `car.json` (-0.48 for the Yaris; check it against that node's `xf`, as `placement` in `crates/import/src/car.rs` reads it). To measure a lamp, find its coloured area in the texture, map those UVs to triangles with barycentric weights, and read the 3D positions; the exhaust comes from the lowest rear bumper vertices. Yaris values: head `[±0.5, 0.19, -2.0]`, tail `[±0.615, 0.41, 1.69]`, exhaust `[-0.4, -0.25, 1.72]`. There is no night-time viewer flag; check the lamps with `--game-shot=300 --car=<id> --cam=three_quarter`.

**Texture edit loop.** A hand-edited texture reaches the game only through the .blend: replace the `car_body_texture` image in the saved `car_body.blend` with the edited file, run the export command above again, then rerun the importer (`cargo run --release -p import --bin import -- --out build/neutral`).

# car-from-video log

Newest at the bottom. One entry per problem or run: **date · car · phase · symptom · cause · fix · skill/script changed?**
Read this before every run; append to it whenever something goes wrong or is learned.

## 2026-12-13 · (none yet) · setup
The skill was written from the existing Object Capture pipeline (`tools/car_scan`, `features/car-scanning.md`) and has not been run. Untested guesses to confirm on the first run, and to correct here:
- which splat trainer works on the user's machine (Brush / OpenSplat / Nerfstudio);
- how to show the splat in Blender (which add-on, or a coloured point cloud fallback);
- `tools/car_splat/colmap_to_poses.py` does not exist yet; the axis conventions in phase 2 step 4 are unverified;
- whether `texturing.paint_from_video` works with the low-poly body as its own occluder (its depth image is built from `surface_points`);
- how to get wheel positions with no scan (`wheels.py` needs one).

2026-12-13 correction: the first draft extracted a reference mesh from the splat. The user wants to model over the splat itself, so that step is gone.

## 2026-12-21/22 · 2013 Toyota Yaris 5-door · first run, all phases
Source: YouTube dealer walkaround UbLZpPWNIjE, 12–36 s used. 24 s, 30 fps, 4K; all 720 frames registered (720/720). Result: run OK; texturing ran; roof and underside coverage still being improved. Skill and `features/car-scanning.md` changed.

Untested assumptions from 2026-12-13:
- Splat trainer: **held**. Brush 0.3.0 worked. OpenSplat and Nerfstudio were not tried.
- Show the splat in Blender: **held**, with KIRI 3DGS Render 5.1.0 in Render mode. No point-cloud fallback was needed.
- `colmap_to_poses.py` and its axis conventions: **held**. The script now exists and its output drove texturing. `check_colmap_to_poses.py` was not re-run for this entry.
- `paint_from_video` with the body as its own occluder: **partly held**. The low-poly body works as occluder via `texturing.surface_points`, but `texture_frames.py` does not call `paint_from_video`; it has its own frame sampler. Skill now says so.
- Wheel positions with no scan: **failed as planned**. `wheels.py` needs a scan. Hub positions measured on the splat worked (front y 1.33–1.34, rear y −1.32, z ≈ 0.30, track ≈ 1.49), but the wheel texture needs a new step: rectify a head-on wheel from a frame by homography, then symmetrise it.

New findings:
- `sequential_matcher` and `matches_importer` abort in faiss on COLMAP 4.2.1 (Homebrew, CPU). Fix: explicit overlap-10 pair list with `--SiftMatching.cpu_brute_force_matcher 1`. Skill and features updated.
- Masks must match the undistorted image size. Fix: undistort the masks into `colmap/mask_undist/`.
- A mask generator that flags stray green pixels over-masks. Fix: mask only the overlays.
- Eye-level-only orbit leaves the roof untexturable. Fix: prefer a video with a higher pass.
- Scaling to the published length left the wheelbase 3–5% long (2.6–2.64 m against 2.51 m spec). The user chose the splat's own axles.
- KIRI: Edit mode shows points only; background renders are blank; Faces mode fails (missing node group `KIRI_3DGS_Render_To_Faces_GN`); no opacity slider, so use the Multiply input of "3DGS Shader"; never use "Rotate Active To Blender Axes".
- Modelling: a centre cap face doubles and leaves a seam; use Mirror with Clipping and Merge.
- Wheel: the rectified wheel was not rotationally symmetric and wobbled when spun. Fix: centre the rim at (64, 64), symmetrise N-fold, check rotation by 360/N. Method provisional.
- Skill: the phase 4 step said to call `paint_from_video`, which the script does not do. Corrected.
- Roof rule dropped (`--flat-up`, `--flat-min-z`, Photo material name): the roof is touched up by hand in the texture file.
- Long run: an SVD with full matrices on 1.17M points ran for hours. Fix: SKILL rule 4 (cap long script runs with `timeout`).
- Wheelbase: a guess of the axles at 12% of the length gave the wrong wheelbase. Fix: `car_space.py` finds the axles from the low side splats (`find_axles`).
- Coverage: the bake's coverage figure misled (the shared `texturing.surface_points` mixed up corners and xyz, so occlusion samples were off the surface). Fix: `surface_points` samples loop triangles; the bake prints one `COVERAGE` line with exclusive buckets. The Yaris video saw about 42% of the body; the rest is filler.
- Preview script: a false tyre clash came from fan-triangulating concave faces, which put triangles outside their face. Fix: use `loop_triangles`.
- Arches: plain holes at the hubs (radius about tyre radius + 35 mm), with no lining or inner wall; the tyres show through.
- Arches cut afterwards left slivers (rear flaps, then a hook inside a larger side-panel face), so arches are now modelled in, around the `Arch_*` guide circles.
- Skill: the phase 4 steps now name the real scripts (`car_space.py`, `crop_splat.py`, `model_scene.py`, `wheel_texture.py`); `wheel_texture.py` takes `--hub=x,y,z` and `--spokes`.

Run OK: Brush 30k steps, about 75 min on Metal, peak about 6 GB. COLMAP run about 1 h 45 min.

## 2026-12-22 · Yaris · review of the scripts, re-run on the Yaris files
- Bake: far-side faces took the colour of near ones, because the body's large triangles left holes in the depth image. Fix: `dense_surface`. The shipped Yaris texture was baked before this.
- Bake: `Glass`/`Paint` material names were ignored (clearing the materials reset every face to slot 0), gaps were never filled, and `COVERAGE` counted empty atlas. All fixed in `texturing.py`.
- Crop: colour that changes with the view was scrambled, because Brush lists `f_rest_*` alphabetically. Fix: columns are found by name.
- Car space: the 1–99% length made the car too big and the axle search stopped too early; together they caused most of the long wheelbase in the first run. Fix: 0.1–99.9%, and axles centred over a full tyre radius; the Yaris now measures 2.535 m (spec 2.51). Its model keeps the old scale.
- Poses: the documented command used the distorted model, which the script refuses. Fix: `colmap/undist/sparse`.
- `check_colmap_to_poses.py` is now `tools/tests/car_splat_colmap_to_poses.py`.

## 2026-12-22 · 2018 Audi A6 (C8) · all phases
Source: YouTube dealer video lTvC6RTiehA, 4K, 453 s, four exterior shots with cabin footage between them; 297 frames used. Result: run OK. Solve about 11 min, splat 4 min (1280 px, 7000 steps), bake 70 s. The video saw 64% of the body.

- Solve 1: pairing all shots with each other folded the rear onto the front. Solve 2: front-wheel close-ups matched the rear wheel and slid the rear by about a wheelbase, with every frame registered and 0.64 px error, so a splat was trained on it for nothing. Solve 3: without those matches the model split in two. Fix: joined the halves on a painted triangle on the ground. Skill and features updated (pairs, top-down check).
- Bundle adjustment after the join moved the rear 12 cm, because 3 points linked the halves. Fix: triangulate only.
- `car_space.py` left the car turned 1.7°. Fix: one-off turn of `car_space.json` on the four wheel centres. Its own wheelbase figure was 2.84 m; the wheel rims measured 2.97 m (spec 2.924). Since fixed in the script: `straighten` turns the car until its sides mirror each other, and the same files now give 2.921 m.
- `model_scene.py` refuses to overwrite, so a rebuilt scene was silently the old one until the exit code was checked.
- COLMAP option renamed and `timeout` missing on macOS. Fix: SKILL step 7 and rule 4.
- The user modelled without `Glass`/`Paint` materials; the windows from the video looked good, so none were added.
- User correction: I had painted the roof, bonnet and boot flat red because the bake left them pink and patchy. All colour must come from the video, and the user edits what isn't good enough. Cause of the patches: shallow views got almost no weight, so those panels were blended, mirrored and grown. Fix: top panels are sampled on their own (`sample_panels`, next entry), colour is read at 1920 px instead of 640, and the flat `Paint` material is gone.
- The user asked for averaging instead of single frames. Every frame suits the paint (the aerial streak and tarmac specks went), but ghosts the glass; frames within 15 cm suit the glass. Keeping only the darkest views added streaks. Fix: `sample_panels` does paint and glass separately.
- Tried and dropped: avoiding pixels near the car's outline (worse roof), and judging paint per triangle (seams on the roof). Left for hand editing: the stretched windscreen edge on the front half of the roof, which no frame sees well.
- Touch-up (one-off): near-black arch linings, plates blanked.
- Wheel: `--spokes 5` for five twin spokes; the front wheel's close-up gave a cleaner result than the rear's.

## 2026-12-25 · 2006 Renault Clio II Campus 3-door · phases 1-2 and modelling scene
Source: user's phone walk-around, 60 s, 720×1280 portrait, 30 fps, two orbits (second higher), no cuts or overlays. Work dir `build/splat-clio-campus/`. Result: run OK. 360/360 frames, one model, 0.59 px; COLMAP about 2 min plus features and matching; Brush 30k steps in 32 min, 1.97M splats, 225,627 after crop. Sides, ends and wheels sharp; roof and glass reflections weak.

- Frames: the sharpest (Laplacian variance) of every 5, giving 6 fps, 360 frames. No masks.
- Pairs: each frame with the next 10, plus frame i with i+180+d for d in -12..12 step 3 (the same side one orbit, 30 s, later).
- Trained with `--max-resolution 1280 --total-steps 30000 --export-every 5000`, not the skill's 7000 steps. 7000 was not tried.
- `car_space.py` stopped with `could not find the rear axle` (front on the 5000 export): the densest 2 cm bin had 44 splats against the 50 needed, because few splats of this black wet car reach opacity 0.3. Workaround (one-off, script unchanged): fit on a temporary copy of the 15k export with 1.5 added to the `opacity` logit; the resulting `car_space.json` was applied to the 30k splat.
- Scale: `--length 3.811` (auto-data, wheelbase 2.472, track 1.406/1.385). The detected 2.511 m wheelbase was detector error: the rims measure about 2.47-2.49 m, so the length scale stands.
- Crop: `crop_splat.py brush/export_30000.ply car_space.json -o cropped.ply --hubs 0.70 1.255 0.70 -1.255 -0.70 1.255 -0.70 -1.255`. The default crop measures uneven hubs (front y 1.32 and 1.42) and keeps 234,545 splats.
- Scene: `model_scene.py ... --length 3.811 --width 1.639 --wheelbase 2.472 --track 1.406 --wheel-radius 0.292` (185/55 R15, the factory size; the sidewall is not legible at 720p). Six-spoke wheels.
- The scene opens with the splat as black points until the KIRI panel is set to Render mode. In Render mode the splat draws over the `Arch_*` guides, even with In Front on, and some orthographic views (front, top) look smeared while perspective is clean.

## 2026-12-25 · Clio II · phase 3 check
- Symptom: the body came back as reported done with no wheel arches: the side panel runs straight across all four hubs down to z 0.15, so the tyres sit inside it and the bake would paint the filmed wheels onto the side. Otherwise it fits (half body, mirrored, 86 triangles before the mirror, 3.83 × 1.65 × 1.45 m, no holes, normals outward); still named `Cube` in `Collection 4`.
- Cause: not known. Fix: stopped before texturing and asked the user to model the arches around the `Arch_*` guides. Skill already requires this (step 15); unchanged.
- Follow-up: the user chose to have the arches cut with a 10-sided cylinder (radius 0.327, flat at top) on a copy, `model_arches.blend`; the exact boolean came out clean after welding edges under 16 mm and re-triangulating 4 faces (one-off).
- Texture, wheel and export done into `blender/clio/`. 306 of 360 frames used, bake about 75 s, the video saw 68% of the body (29% is underside), 1024 px texture, 336 triangles. Wheel: 5 spokes, front right hub.
- Tyres bled onto the arches, as the body is the only occluder. Fix (one-off): a mask per frame blacking out the wheels on the camera's side, passed as `--masks`.
- `texture_frames.py` bug: black paint is below `glass_saturation`, so `sample_panels` treats the roof and bonnet as glass and keeps one frame's reflections. Fix (one-off, script unchanged): re-sampled roof, bonnet and windscreen at a low brightness percentile over all frames; the roof was also pulled towards the side paint.
- `texturing.py` bug: the plate blanking assumes a white rear plate, so with a yellow one it blanked the bodywork beside it, and it never does the front. Fix (one-off): re-sampled that patch and filled both plates by position.
- `texturing.py`: the bake has no margin, which showed as dark dashed seams. Fix (one-off): grew the islands 8 px.

## 2026-12-25 · Clio II · into the game
- The body floated about 9 cm with the node height copied by eye from the Yaris. Fix: lowered to -0.56 by eye, which was 4 cm too far and closed the arch gap; later set to -0.517 from the formula in `features/car-scanning.md`, with the lamps, exhaust and splitter.
- Twingo suspension mounts failed `suspension_handling.rs` on the narrower track. Fix: rear pivots moved in by half the track difference, front mounts refitted by a temporary search test (one-off).
- An olive strip of background beside the windscreen was resampled from the paint next to it; the `.glb` and `.blend` were re-packed from a file named `car_body_texture.png`, or the embedded image gets a doubled name.
- Run OK: `ghost_effort` 1.178 from `run_balance`; `config`, `game` and `suspension_handling` tests pass. Web build not checked.

## 2026-12-25 · Yaris · new textures on the existing mesh
Source: user-supplied walk-around video, 1280x720, 54 s, a 2014 car. Work dir `build/splat-yaris-2/`; the scripts there are one-offs and are not in `tools/car_splat/`. Goal: replace the body and wheel textures, keeping the mesh and UVs. Result: the user accepted it.

- Frames: the sharpest of each of 360 equal time slices. Pairs: each frame with the next 10, plus frames about 25 s (one orbit) later.
- Camera solve: COLMAP, 360/360 registered in one model, 1.03 px. Then a 7000-step Brush splat for a first alignment.
- Alignment: features picked by hand on orthographic renders of the old textured body and on frames, fitted as a similarity with per-axis scale (`align.py`).
- Refinement: a rigid fit left the mesh and the filmed car apart, so a smooth warp (RBF on the left-right mirrored residuals, `cam.py`) bends the mesh points used for sampling only. The mesh itself is unchanged; wireframes over frames checked it.
- Bake (`bake.py`, `compose.py`): every texel of the existing UVs is sampled from the frames, with the wheels and door mirrors masked out as occluders.
- Bake fixes: roof, bonnet and windscreen use one shared set of frames per panel so the halves match; the mirrors, which are not in the mesh, are painted flat from level close-ups; faces that are black in the old texture keep it; warm road light on the silver paint is pulled towards grey; both plates are filled flat.
- Export: only the image inside `yaris.glb` and `yaris.blend` was swapped, so geometry, UVs and names stay. In Blender, unpack the image (`method='REMOVE'`) before packing new bytes, or the old ones are kept without any error.
- Wheel: rectified from this video and symmetrised.
- Known flaws, left as they are: front side windows look noisy, the wheels are dark, the rear bumper has streaks.

## 2026-12-25 · 1996 Dodge Viper GTS · phases 1-2 and modelling scene
Source: YouTube dealer video nXtoaPMofGc, 17-63 s used, 1080p, one shot round the car with two dips into the cabin. Work dir `build/splat-viper/`. Result: run OK. 345/345 frames, one model, 0.90 px; matching 1 min, mapping 3 min, Brush 7000 steps about 4 min, 175,200 splats, 103,820 after crop. Replaces the body of the game's `viper`, which was an RT/10 roadster.

- Frames: the sharpest of every 4. The title overlay (first 126 frames) is masked for COLMAP too, with `--ImageReader.mask_path` (files named `<frame>.jpg.png`).
- Pairs: each frame with the next 10, plus the loop's start with its end, and the frames before each cabin dip with those after it.
- `car_space.py` put the ground 0.6 m too high (height 0.61 m, wheelbase 0.92 m): it took the fullest layer of splats as the floor, and a polished floor has few solid splats. Fix in the script: the lowest well-filled layer near the car. The Clio's fit moves by about 1 cm. Test added to `car_splat_crop.py`.
- The script's 2.57 m wheelbase is detector error, as on the Clio: the rims measure 2.45 m (spec 2.444). One-off: `car_space.json` shifted 12.5 mm in y and 5 mm in x onto the rim centres, and the crop given `--hubs`. Spec-sized wheels drawn over nine frames cover the real ones.
- Scene: `--length 4.488 --width 1.924 --wheelbase 2.444 --track 1.527 --wheel-radius 0.33`. The real tracks are 1.514 front and 1.539 rear, and the tyres 0.326 and 0.333 m. The `Guides` outline is centred between the axles, but the car sits about 14 cm further back.

## 2026-12-25 · 1996 Dodge Viper GTS · phase 4
Result: in the game as `viper`, replacing the RT/10 body. 356 triangles.

- Mesh: saved in Edit Mode, so scripts must switch to Object Mode first. Six inner faces (one on x = 0, five under the rear window) were deleted from a copy; the user's `model.blend` is unchanged.
- Bake: wheels masked out, frames 325-440 and 880-992 (cabin) skipped, and `--no-plate` added because the white stripes would have been blanked as a plate.
- Reflections: the glass, the outer bonnet and the deck take a low percentile of all frames (25 to 35) instead of the median. The roof and rear stripes were better from the normal bake. Arch linings darkened, islands grown 8 px against dark seams. One-off script `post.py` in the work dir.
- Wheel: front right hub, `--spokes 5`. The other three hubs gave twisted or blurred spokes.
- Game: wheelbase 2.6 to 2.444, wheel radius 0.34 to 0.33, node height -0.553, `ghost_effort` 1.105 to 1.161 from `run_balance`. Track (1.55) and suspension mounts kept: `suspension_handling.rs` passes. Lamps, twin centre exhausts and the splitter height moved to the new body.
- Known flaws, left for hand editing: the bonnet vents are smeared, the roof stripes have a smudge above the windscreen, and the stripe edges wobble a little.

## 2026-12-26 · 1992 Dodge Viper RT/10 · phases 1-2 and modelling scene
Source: YouTube walk-around FJJv_38XQ6Y, 94 s, 720p, one shot: a full orbit, then close-ups back round to the front. Work dir `build/splat-viper-rt10/`. The user wanted this car, not the GTS. Result: run OK. 359/377 frames, one model, 0.41 px; matching 3 min, mapping 5 min, Brush 7000 steps about 7 min, about 112,000 splats after crop.

- Frames: the sharpest of every 7, without the cabin (2030-2215). Pairs: the next 10, plus each close-up pass with the orbit frames of the same side.
- `car_space.py` turned the car 3.2 deg and made it 1.4% too big. One-off: `align.py` fits the four rims to the 2.444 m wheelbase. Spec-sized tyres then cover the real ones in nine frames.
- `crop_splat.py` measured one rear hub 18 cm off, so it was given `--hubs`.
- The user's GTS body with the rear cut out matches this car closely; it was appended in its own collection, `Viper mesh`.

## 2026-12-26 · 1992 Dodge Viper RT/10 · phase 4
Result: in the game as `viper`, "Serpent RT/10", replacing the GTS body. 374 triangles.

- Bake: tyres masked, frames 2500-2640 skipped, `--no-plate`. 289 of 359 frames used, 66% of the body seen.
- Reflections: on glossy red paint a low brightness percentile brings out trees and sky, so the roof, bonnet and boot lid take the 20th to 30th percentile of (green + blue) / red instead. The result is blurred along the panel (12 px, roof 22 px), keeping thin dark lines from the plain bake. The windscreen uses the brightness percentile, as on the GTS. One-off `post.py` in the work dir; it caches the slow percentile step in `tex/panels.npy` (delete it after a new bake).
- Wheel: front right hub, `--spokes 3`. The front left hub was never seen side-on.
- Export: `export.py` does not write `<car>_car_body_texture.png`, which the game reads. Copy `tex/car_body_texture.png` there by hand, or the new mesh shows the old texture.
- Game: exhausts moved to the ends of the side pipes. Wheelbase, wheel radius, height, lamps and splitter kept from the GTS.
- Known flaws, left for hand editing: a dark smudge at the left bonnet vent (the right one is lost), a soft patchy bonnet, and "VIPER" and "DODGE" lettering that is only faint marks.

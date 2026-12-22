# Car Scanning (video → game body)

**Source:** `tools/car_scan/scan.sh` (driver), `tools/car_scan/mask.swift`, `tools/car_scan/cameras.py`, `tools/car_scan/register.py`, `tools/car_scan/capture.swift`, `tools/car_scan/align.py`, `tools/car_scan/process.py`, `tools/car_scan/texturing.py`, `tools/car_scan/texture.py`, `tools/car_scan/wheels.py`, `tools/car_scan/wheel_math.py`, `tools/car_scan/wheel_inspect.py`, `tools/car_scan/preview.py`, `tools/car_scan/export.py`, `tools/car_scan/open.py`

**Tests:** the splat route's scripts have `tools/tests/car_splat_*.py` (run each with `python3`; needs numpy and Pillow). For the Object Capture route, `tools/tests/car_scan_failures.py` checks with stub tools that `scan.sh` stops at a failed stage; the bodies themselves are checked by eye from the preview renders.

Turns a walk-around video of a car (a Forza garage orbit, the setup the F-150 was filmed in) into a ~1000-triangle textured
body glb like `blender/mx5/mx5.glb`. Runs on macOS only: the reconstruction is Apple's Object
Capture (`RealityKit.PhotogrammetrySession`), which needs Xcode command-line tools for `swiftc`.
Also needs `ffmpeg` and Blender (`/Applications/Blender.app`, override with `$BLENDER`).

## Running it

```
tools/car_scan/scan.sh ~/Downloads/video.mp4 /tmp/scan-f150 5.0 --wheel-radius 0.37 --clearance 0.22
```

The third argument is the car's real length in metres (the scan has no scale of its own). Work
files stay in the work dir; each stage is skipped when its output already exists, so after the
slow Object Capture step (~5–10 min) you can rerun with different `process.py` options in under a
minute. Check `<work>/preview.png`; if the car faces backwards rerun with `FLIP=1`.
A stage that fails stops the run, so `preview.png` never shows an earlier run's body as the new one;
the preview stage's output is in `<work>/preview.log`.

Stages:

1. **Frames** — `ffmpeg` samples `FPS` (default 9) frames per second. ~1600 frames of a
   2–3 minute orbit worked well; Object Capture skips blurry or duplicate frames itself.
2. **Mask** — `mask.swift` writes a mask per frame (white = the car) with Vision's subject lifting
   (`VNGenerateForegroundInstanceMaskRequest`, the biggest subject found). Extreme close-ups where
   it finds no car get no mask and are simply skipped by the carving. `mask <frames> <masks> 160`
   does every 160th frame only, for a quick check.
3. **Reconstruct** — `capture.swift` runs Object Capture on the **unmasked** frames at `full` detail,
   giving `model.usdz` (car plus garage floor), and saves every camera's position and lens to
   `model.usdz.poses.json`. Frames must be in camera order; set `UNORDERED=1` when mixing videos.
   Don't black out the background first: the garage is what pins the cameras down. Blacked-out
   frames rebuilt the black as a shell glued to the car, and on the wrapped F-150 placed part of
   the orbit a truck-length off, so the whole truck came out twice. Handing Object Capture the masks
   directly (`PhotogrammetrySample.objectMask`) was also tried: it ignored them.
4. **Align** — `align.py` first carves away everything that isn't the car: it projects each
   scan vertex into every third saved camera and deletes any that land outside that frame's mask
   more than 15% of the time. That removes the garage floor and walls by position rather than
   colour, so dark tyres survive. It
   then crops what's left (drops a flat floor if one remains, keeps the bulky loose piece), turns
   the scan's long axis onto +Y, scales it to the given length and sits it on the ground.
5. **Process** — `process.py` levels the scan on its four tyre contacts and centres it between the
   axles. The body is then built not from the scan but from an outer **shell**: 4 cm voxels kept
   wherever (nearly) every saved camera saw the car, never the background, so it is closed, with
   solid windows, a whole roof and no interior. `--open-box` cuts an open load space (a pickup's
   bed) back out of it, since an outline can't see one. The shell is sliced at `--clearance`, gets
   dark wheel arches cut for the game's own wheels, is decimated, and has the scan's colour baked
   onto it. Where the bake found no scan within 12 cm (windows, holes) it paints flat colour: dark
   glass above `--glass-min-z`, the car's paint elsewhere. Then it paints over the rear number
   plate. Output: `body/car_body.glb` + `.blend`. `cameras.py` holds the camera maths shared with
   `align.py`.
6. **Preview** — `preview.py` renders it from four angles into `preview.png`.

To look it over in Blender, with the full scan parked beside the game body:
`$BLENDER <work>/body/car_body.blend --python tools/car_scan/open.py`.

## Two videos: shape from a wrap, colour from the paint

Plain gloss paint gives photogrammetry almost nothing to match, so the scan comes out holey. Film the
car twice in the same spot, garage and lighting: once in a random high-contrast wrap (camo, noise;
not stripes or checks, which repeat) and once in its real paint, matte if possible. Then:

```
PAINT=~/Downloads/paint.mp4 tools/car_scan/scan.sh ~/Downloads/wrap.mp4 <work> <length_m> [options]
```

The wrap video goes through the whole pipeline above and gives the shape. The paint video is never
reconstructed (it would be holey too). Instead:

1. `PAINT_FPS` (default 3) frames per second are taken from it.
2. One camera-finding-only Object Capture run (`capture ... poses`) goes over every third wrap frame
   and all the paint frames together, unmasked: the garage, tyres, trim and glass are the same in both
   videos and tie them into one space. It writes `joint.usdz.poses.json`.
3. `register.py` fits the scale, rotation and offset that carry that run's wrap cameras onto the wrap
   reconstruction's own cameras, and moves the paint cameras across with it (`paint.poses.json`). It
   refits on the best-agreeing half, because some cameras come out misplaced in one run (on the
   F-150 a misplaced stretch of the wrap run is also what doubled its bed); the printed misfit
   should be well under 1% of the orbit radius.
4. `process.py --paint-poses --paint-frames` colours each texel from the paint frames that see it
   most head-on, skipping any frame where another part of the car is in front of it (checked against
   the scan's depth from that camera). Spots no paint frame faced get the same flat fill as holes.

## Hand-modelled bodies (`texture.py`)

The automatic body (`process.py`'s outline shell, decimated) is still rough. The F-150 instead used a
low-poly body modelled by hand over the levelled scan, then textured by `texture.py`:

```
$BLENDER -b <scan.blend> --python tools/car_scan/texture.py -- <outDir> --body <object> \
    --wheel-radius 0.37 --cut-radius 0.42 --glass-min-z 1.3 --paint-poses <work>/paint.poses.json --paint-frames <work>/paint_frames
```

`<scan.blend>` holds the levelled scan (its custom properties link it back to the saved cameras:
`usd_to_aligned`, `levelling`, `poses`, `masks`) and the hand-made body, which must sit over the scan
exactly as saved. Modifiers (e.g. a Mirror) are applied, wheel arches are cut, with a tub left over each
wheel where an arch would punch through a floor (a pickup's bed), and it is given fresh UVs. Pass
`--no-cut` when the body already has its arches modelled (the MX-5 did). Without a paint video the colour
is baked straight from the scan's own texture, as for the MX-5 (`--scan car_scan`). The baking,
paint projection, glass and gap fills and plate blanking are `texturing.py`, shared with `process.py`.
`open.py` parks the scan 3 m to the side for comparison.

## Scanned wheels (`wheels.py`)

```
$BLENDER -b <scan.blend> --python tools/car_scan/wheels.py -- <outDir> --poses <work>/paint.poses.json \
    --frames <work>/paint_frames --values blender/<car>/wheel_scan.json
$BLENDER -b <scan.blend> --python tools/car_scan/wheel_inspect.py -- <outDir> [<scan object>]
```

`wheel_inspect.py` reads its arguments after `--` and prints its usage and exits when there are none.

With no `--poses`/`--frames` the colour comes from the scan's own texture (`texturing.colour_from_scan`), for a scan
made in the car's real paint; `--scan <object>` names the scan when it carries no camera link (the MX-5's didn't).

Builds one game wheel from the scan's four (`wheel_math.py` holds the maths and runs a self-check on synthetic
wheels: `python3 tools/car_scan/wheel_math.py`):

1. **Fit** — each wheel is fitted as standing on its ground contact, axle along ±x (`fit_standing`): the radius
   is the circle through the contact with the most scan points on its lower half, where only the tyre's outline
   is (the arch is all above, the crowded face sits off the ring). A free fit wandered badly: the scan sees too
   little of a tyre's inner side. Points up to 0.15 m outward of the tyre are kept, as a hubcap stands proud.
2. **Unwrap** — a sample point per image cell, laid on the fitted wheel (`cell_points`): the face at each
   ring's outermost scan depth (`face_profile`), the tread across its width; the paint video colours them
   (`texturing.paint_from_video`). Sampling per cell, not per scan point, keeps the images full: the F-150's
   scan has ~800 points per wheel against 9 216 cells.
3. **Average** (`symmetrise`) — the face folded over its spoke repeat and averaged across the wheels (lined up
   by turn first), the tread averaged all the way round. The light's direction is fixed while the pattern
   repeats, so its baked highlight cancels. Face rings and tread rows no wheel showed copy the nearest seen one.
4. **Rebuild** — a lathe: the dished outer face, the tread, and a flat inside face in plain tyre colour, 16
   sides, ~580 tris; texture = the face as a disc beside the tread strip. Writes `wheel.glb`,
   `wheel_texture.png` and `fits.json`, and prints `MEASURED wheel_radius … wheel_width …`.

Claude's judgement calls go in `blender/<car>/wheel_scan.json` (`spokes`, `include`, `max_radius` — a cap on the fitted
radius for a tight arch that otherwise outscores the tyre, as on the MX-5 — per-wheel `nudges` of
`centre` [dy, dz] and `axle_deg` [yaw, pitch]), made from `wheel_inspect.py`'s renders: `check_<wheel>.png` (the
wheel face-on, 500 px/m, 10 cm grid, fitted circle and centre in pink: the circle should sit on the tyre's edge)
and `spin_<deg>.png` (the built wheel at four turns: a highlight that turns with it is light that didn't
average out). The suggested spoke count is unreliable on near-round hubcaps; read it off `check_*.png`.

Then cut the body's arches at the measured wheels (`texture.py`/`process.py --wheel-values <outDir>/fits.json`,
which also sets the cut radius) and give the car's `config/catalogue/cars.json` entry `wheel_radius`,
`wheel_width_front/rear`, `track` and `wheelbase` from `fits.json`. The game draws each wheel as the shared tyre
cylinder from `car.json`, placed and sized from those fields and textured with the entry's `wheel_texture`
(`crates/render/src/car.rs` → `from_scene`); the lathe `wheel.glb` itself is not drawn.

## Per-car options (`process.py --help`)

Everything else is derived from the scan (wheel search zone from its length and width, rear
bumper and plate from its tail). What has to be given per car:

- `--wheel-radius` / `--cut-radius` — tyre radius, and how big an arch to cut around it.
- `--axle-zone MIN MAX` — only if the WHEELS line prints nonsense (body comes out tilted): the
  distance from the car's middle to search for each axle's tyre contacts, which must bracket
  half the wheelbase. Defaults to 40–92% of half the car's length.
- `--clearance` — height below which the scan is discarded (Object Capture fills the underside
  down to the floor).
- `--glass-min-z` — beltline height; filled-in surfaces above it are painted as glass.
- `--open-box X0 X1 Y0 Y1 Z0` — an open load space to cut out of the shell, in metres after
  levelling (origin midway between the axles, length along Y).

The game's wheels sit at the WHEELS contacts the process step prints, so the car's `wheelbase`
in `cars.json` must match the scan's (the MX-5's 2.25 m) or the wheels clip the arches.

## Into the game

The MX-5 (`blender/mx5/`) went in the same way, its old hand-made body reshaped over the scan, with arches
modelled (`texture.py --no-cut`), and its wheels coloured from the scan. The F-150 (`blender/f150/`) went in this way: hand-modelled body textured with `texture.py`, then
`export.py`, a `cars.json` entry whose `track`/`wheelbase`/`wheel_radius` match the scan's WHEELS
contacts and arch cut, and an `F150Body` node in `car.json` (the car scene `crates/import/src/car.rs` turns into `car.tscn.tapn`) sitting at minus the car's settled ride
height (wheel radius + axle travel − mount height − suspension sag), since the exported body's origin is on the ground.

```
$BLENDER -b <work>/body/car_body.blend --python tools/car_scan/export.py -- <work>/body blender/<car> <car>
```

writes `blender/<car>/<car>.glb` + `.blend` with the nose on +X like the other bodies. Add the glb and its
texture to `assets.json`, and name its `car.json` node `<Name>Body` with the car's `cars.json` id in it: the
game picks a car's body as the top-level node ending in `Body` whose lower-cased name contains the id
(`crates/app/src/viewer.rs` → `body_node`). See [rendering.md](rendering.md) (Authored body models).

## Splat route (car-from-video)

For a car with no usable Object Capture scan. The procedure is `.claude/skills/car-from-video/SKILL.md`; this section holds the details, and `.claude/skills/car-from-video/LOG.md` holds each run. The splat is only a visual guide: no mesh is extracted, the user models over it, and the colour comes from the source frames. Scripts are in `tools/car_splat/`; the first run was the 2013 Toyota Yaris 5-door (2026-12-21/22).

**Video.** A 24 s, 30 fps 4K clip gave 720 frames, and all 720 registered. For a short clip, extract every frame rather than a 300–800 sample. Check the end of the clip for the camera going into the cabin, drop those frames everywhere, and pass them to texturing with `--skip-frames`. Dealer overlays (text, logos, prices) need masks, black = ignore. An eye-level-only orbit leaves the roof untexturable, so prefer a video with a higher pass. Record the source and licence in `blender/<car>/SOURCE.md`.

**COLMAP 4.2.1** (Homebrew, CPU only). Use one OPENCV camera for the whole clip.

```
colmap feature_extractor --image_path <work>/frames --database_path <work>/colmap/database.db --ImageReader.camera_model OPENCV --ImageReader.single_camera 1 --SiftExtraction.max_image_size 1920 --SiftExtraction.max_num_features 4096
colmap matches_importer --database_path <work>/colmap/database.db --match_list_path <work>/pairs.txt --match_type pairs --SiftMatching.cpu_brute_force_matcher 1
colmap mapper --image_path <work>/frames --database_path <work>/colmap/database.db --output_path <work>/colmap/sparse
colmap image_undistorter --image_path <work>/frames --input_path <work>/colmap/sparse/0 --output_path <work>/colmap/undist --output_type COLMAP
```

- `pairs.txt` pairs each frame with the next 10 (one `name_a name_b` per line). `sequential_matcher` and `matches_importer` without the brute-force flag abort in faiss on this build.
- Extra loop-closure pairs changed nothing. The extraction settings above took about 1 h 45 min for this clip.
- No script makes the masks: write one image per frame, with the frame's own file name, black over the overlays and white elsewhere.
- Undistort the masks the same way into `colmap/mask_undist/`. Masks must be the undistorted size; the full-size originals don't line up.
- A mask generator that flags stray green pixels over-masks. Mask only the overlays.

**Splat training: Brush 0.3.0** (`brush_app`, GitHub release, aarch64, Metal). Put the undistorted masks in `masks/` inside the dataset directory, with the same file stems as `images/` (`ln -s ../mask_undist/images <work>/colmap/undist/masks`); Brush reads them with no flag.

```
brush_app <work>/colmap/undist --max-resolution 2560 --total-steps 30000 --export-every 5000
```

This peaked at about 6 GB and took about 75 min. Splat growth stops at 15k steps by default. Wrap long script runs in `timeout` (see the LOG for an SVD that ran for hours).

**Car space.** `car_space.py` straightens and scales the trained splat into car space and writes `car_space.json`:

```
python3 tools/car_splat/car_space.py <splat.ply> <work>/colmap/sparse/0 --length <m> --front-frame <frame> [--wheelbase <m>] -o <work>/car_space.json
```

- `--length` is the published length in metres. `--front-frame` is required (a frame showing the front, e.g. `00274`): it is the only way the nose is set.
- `--wheelbase` is optional; it warns if the measured wheelbase is more than 5% off.
- Up comes from a ground-plane fit (0.6° from the camera-orbit plane on the Yaris). The axles are the centres of the low side splats within a tyre radius of the densest spot, not guessed as a share of the length (a 12% guess gave the wrong wheelbase).
- Car space is metres, +Z up, +Y nose, x = 0 at the centre, ground at z = 0, origin mid-axle.
- The scale matches `--length` to the car's 0.1–99.9% extent. The Yaris was modelled when this was 1–99%, which cut off real bodywork and made the car too big: it measured a 2.62 m wheelbase and 1.727 m width against 2.51 m and 1.695 m. The same splat now gives 2.535 m and 1.700 m. The Yaris keeps its first `car_space.json`, because the body was modelled over it.
- On that first fit the wheelbase was 2.6–2.64 m, so the length was not forced to the published one. The user chose the splat's own axles (`wheelbase` 2.64 in `cars.json`); the length is recorded in `notes`.
- Convert the poses: `python3 tools/car_splat/colmap_to_poses.py <work>/colmap/undist/sparse <work>/car_space.json <work>/poses.json`. It needs the undistorted model and refuses the OPENCV one in `sparse/0`.

**Crop the splat.** `crop_splat.py` keeps a box around the car, `--margin` metres (default 0.1), with ground discs under each tyre (`--disc-radius`, default 0.35 m) and opacity ≥ `--min-opacity` (0.05). It transforms positions, rotations, scales and SH degrees 1–3 with the car:

```
python3 tools/car_splat/crop_splat.py <splat.ply> <work>/car_space.json -o <work>/cropped.ply [--hubs x1 y1 x2 y2 x3 y3 x4 y4]
```

`--hubs` takes the four tyre centres in car space; they are measured from the car if omitted, and it stops if a corner has no low splats. Splat properties are looked up by name, because Brush writes them in alphabetical order (`f_rest_1`, `f_rest_10`, …). Never subsample at random: about 200k splats pans smoothly.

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
- Model the arches into the side panel outline around the `Arch_*` guide circles, and don't cut them afterwards: cutting left slivers and flaps on the Yaris. The opening is the tyre radius + 35 mm, with no lining or inner wall; the tyres show through it.
- `texture_frames.py` warns, `N faces inside the FL tyre`, for body faces in each tyre's space (tyre radius + 15 mm, `--wheel-width` 0.2 m wide). Pass the same `--wheelbase`, `--track` and `--wheel-radius` to get it.
- Keep the object transform at identity; normals outward; no UVs needed.
- Put the body in the `Body` collection. Don't model wheels.

**Texturing.** `texture_frames.py` runs inside Blender. It uses the low-poly body as its own occluder and its own frame sampler, not `paint_from_video`. The occluder is `dense_surface`, a point every 1.5 cm: the few points per triangle of `texturing.surface_points` suit a dense scan, but on the Yaris's large triangles they let half of the hidden surface take the colour of whatever was in front.

```
$BLENDER -b <work>/model.blend --python tools/car_splat/texture_frames.py -- <work>/tex --body <object> --poses <work>/poses.json --frames <work>/colmap/undist/images --masks <work>/colmap/mask_undist/images --skip-frames 660-720 --no-cut --wheelbase <m> --track <m> --wheel-radius <m>
```

- Defaults: weighted median across views (`--combine median`), blur drop 15% (`--blur-drop`), mirror fill for poorly seen texels (`--poor-weight 0.5`).
- Material names set the treatment, matched by lower-case prefix: `Glass` (dark glass), `Paint` (flat paint).
- `--no-cut` only when the arches are modelled; otherwise pass `--wheel-values` (a `fits.json`).
- The bake prints one `COVERAGE` line with exclusive buckets (each texel counted once; empty atlas is left out). The Yaris video saw about 42% of the body; the rest is filler.
- The roof, bonnet and boot are seen only at shallow angles from an eye-level orbit. Touch them up by hand in the texture file and re-import it. Painting in Blender only changes the image packed in that `.blend` until it is saved with Image > Save; the export must use the `.blend` or PNG that holds the edit (on the Yaris, the edit lived in the image packed in `yaris_with_wheels2.blend`).
- A posed frame that isn't in `--frames` is left out with a `WARNING: N of M posed frames are missing`: extract the frames again before trusting the colour.
- Tests: `python3 -m unittest -v tools/tests/car_splat_texture_frames.py`.

**Wheels.** Every car shares one tyre mesh. Each car needs its `cars.json` fields (`wheel_radius`, `wheel_width_front`, `wheel_width_rear`, `track`, `wheelbase`, `body`, `wheel_texture`) and `blender/<car>/wheel.png`, 128×128 like the MX-5's (rim radius 49 px, near-black rubber outside). `wheels.py` needs a scan, so it can't be used here. Yaris hubs measured on the splat: front y 1.33–1.34, rear y −1.32, z ≈ 0.30, track ≈ 1.49.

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
- Export: `$BLENDER -b <work>/tex/car_body.blend --python tools/car_scan/export.py -- <work>/tex blender/<car> <car>`, unchanged. `texture_frames.py` writes `car_body.blend`, `car_body.glb` and `car_body_texture.png` into its out dir. `export.py` expects a .blend with a `car_body` object and a `car_body_texture` image. The glb embeds the texture, and `crates/import/src/scene.rs` names embedded images `<file stem>_<image name>.png`, giving `<car>_car_body_texture.png`.

- `cars.json`: every field is required. `max_hp` is damage hit points, not engine power (power comes from `engine`). `body` is `[width, hull height, length]`, with the hull height about 0.5 by convention.
- `car.json`: the body node is named `<Car>Body` (`YarisBody`), and its `xf` rotates it, because the game's nose is +X and car space's is +Y. Copy the mx5 or f150 node.
- Preview: `cargo run --release -p app --bin viewer -- --game-shot=300 --car=<id> --cam=side`.

**Lamps and exhaust.** A new car needs `lamp_offsets` (`head` and `tail` pairs) and `exhaust_offsets` in `config/game.toml`, and a kit in `config/catalogue/aero_kits.json` (copied from the closest car's and scaled to the body), or it drives without lamps. Both are in the game frame: metres, -Z forward, +Y up, -X left, origin at the car centre. From the exported glb, game = (glb.z, glb.y - offset, -glb.x), where offset is the `YarisBody` `xf` y translation in `car.json` (-0.48 for the Yaris; check it against that node's `xf`, as `placement` in `crates/import/src/car.rs` reads it). To measure a lamp, find its coloured area in the texture, map those UVs to triangles with barycentric weights, and read the 3D positions; the exhaust comes from the lowest rear bumper vertices. Yaris values: head `[±0.5, 0.19, -2.0]`, tail `[±0.615, 0.41, 1.69]`, exhaust `[-0.4, -0.25, 1.72]`. There is no night-time viewer flag; check the lamps with `--game-shot=300 --car=<id> --cam=three_quarter`.

**Texture edit loop.** A hand-edited texture reaches the game only through the .blend: replace the `car_body_texture` image in the saved `car_body.blend` with the edited file, run the export command above again, then rerun the importer (`cargo run --release -p import --bin import -- --out build/neutral`).

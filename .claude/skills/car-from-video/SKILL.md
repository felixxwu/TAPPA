---
name: car-from-video
description: Walk the user through making a game car body from a video of the real car. The user sources the video and hand-models the low-poly mesh in Blender over a Gaussian splat; Claude runs frame extraction, camera solving, splat training, reference-mesh export and the final texturing. Use when the user wants to add or redo a car body from video or a splat. Self-improving: every problem is logged in LOG.md and this file is updated.
---

# car-from-video

Pipeline: **video → frames → camera poses → Gaussian splat → reference mesh → (user models low-poly in Blender) → texture from the source frames → game glb.**

The user does exactly two things: **source the video** (phase 1) and **model the low-poly body** (phase 4). Everything else is yours to run.

## Rules for this skill

1. **Read `LOG.md` first**, every run. It holds problems earlier runs hit and what fixed them.
2. **Self-improve.** Whenever something fails, surprises you, needs a workaround, or the user corrects you: append an entry to `LOG.md` (date, car, phase, symptom, cause, fix), then edit this file or the script so the next run avoids it. Do both in the same turn, before moving on. If a fix was a one-off, say so in the entry and leave SKILL.md alone.
3. Keep it automatic: if a step needs a script that doesn't exist yet, write it (under `tools/car_splat/`), then record in `LOG.md` that it was first used on this car and what it was checked against. Scripts are only trusted once a run has used them end to end.
4. Don't ask the user to run commands. Ask only for the things in phases 1 and 4, plus the few facts in phase 2.
5. Repo rules apply (`CLAUDE.md`): no comments in `crates/`, update `features/car-scanning.md` when the pipeline changes, tests where logic is added.

## Where it runs

- Splat training needs a GPU. The cloud container has none and no COLMAP. Use the user's machine (`list_computer_folders` → `request_computer_folder`), which is a Mac like the rest of `tools/car_scan` (macOS-only). On Apple silicon use **Brush** (Rust, wgpu) or **OpenSplat** (Metal) for training; on an NVIDIA box use **Nerfstudio splatfacto**. Pick what is installed, log the choice.
- Poses: **COLMAP** (`brew install colmap`) or Nerfstudio's `ns-process-data video`. Use a per-image camera model if several videos are mixed.
- Blender at `$BLENDER` (default `/Applications/Blender.app/Contents/MacOS/Blender`), `ffmpeg` on PATH.

## Phase 1 — the user sources the video (guide them)

Tell the user what to find, then wait for a path or URL:

- **One continuous walk-around of one car**, ideally a full orbit with a second pass higher and lower. 2–3 minutes. Dealer, auction (Bring a Trailer) and press walkarounds are good sources; Forza garage orbits worked for the F-150.
- Same car, same day, same place, **overcast or even light**, no moving people or other cars, doors shut.
- 1080p or better, steady, **not heavily stabilised or cropped** (a warping stabiliser breaks pose solving), no cuts or zooms. Several videos only if they match in light, exposure and car (see LOG.md for what happened before); a patterned-wrap video plus a real-paint video is the two-video route in `features/car-scanning.md`.
- Check the file: `ffprobe` resolution, duration, fps. Extract 6 frames (`ffmpeg`) and look at them: car fully in frame, sharp, reflections not dominating. If it is poor, say why and ask for another.
- Record the source URL and licence note in the car's `blender/<car>/SOURCE.md`.

## Phase 2 — automatic reconstruction (Claude runs it)

Ask the user once for: the car's **real length in metres**, and its tyre radius if known (as in `scan.sh`). Work dir: `/tmp/splat-<car>` (or the user's choice). Skip any stage whose output exists.

1. **Frames**: `ffmpeg -vf fps=<n>` to `frames/` (aim for 300–800 sharp frames; drop blurry ones).
2. **Masks**: reuse `tools/car_scan/mask.swift` (macOS Vision) into `masks/`.
3. **Poses**: COLMAP on the unmasked frames (the background pins the cameras). Undistort to pinhole.
4. **Convert poses** to the format `tools/car_scan/cameras.py` reads (`<frame>.jpg` → `translation`, `rotation_xyzw`, `intrinsics_columns`, in ARKit-style axes: camera looks down −Z, +Y up). Write this as `tools/car_splat/colmap_to_poses.py`. Check it by projecting a few reference-mesh vertices into a frame and looking at the overlay.
5. **Train the splat** on the frames and poses. Keep the `.ply`.
6. **Reference mesh**: extract a dense mesh from the splat (2DGS, SuGaR or TSDF/Poisson on rendered depth), carve away the background with the masks as `align.py` does, scale to the real length, level on the tyre contacts. Save `scan.blend` carrying the same custom properties `texture.py` expects on the scan object: `usd_to_aligned`, `levelling`, `poses`, `masks` (see `align.py`). The splat's own coordinates play the role of "USD" space.
7. **Open it for the user**: Blender with the reference mesh (and the splat via an importer if the user wants it) at the aligned origin (origin midway between the axles, nose on +Y, car on the ground), as `open.py` does. Tell them the file path.

Alignment check before handing over: import two cameras with their frames as background images; the reference mesh must line up with the car in each. If not, fix before phase 3 and log it.

## Phase 3 — the user models the low-poly body

Hand over with these constraints (state them in plain words):

- Model the body **over the reference mesh without moving or scaling the reference**; leave the scan where it is and keep the body's transform unapplied-free (location/rotation/scale untouched on the scan; the body must sit over it exactly as saved).
- A few hundred to ~1000 triangles; symmetry with a Mirror modifier is fine (texturing applies modifiers).
- Wheel arches either cut by the texturing step (default) or modelled (`--no-cut`).
- Save into the same `scan.blend`, and tell me the body object's name.

## Phase 4 — automatic texturing and export (Claude runs it)

1. Texture from the source frames: `$BLENDER -b scan.blend --python tools/car_scan/texture.py -- <out> --body <object> --wheel-radius … --cut-radius … --glass-min-z … --paint-poses <poses.json> --paint-frames <frames>` (options in `features/car-scanning.md`). Where the reference mesh was a splat extraction, its own texture is worse than the frames, so always pass the frames.
2. Render `preview.py`; read the PNGs. Check smearing at silhouettes and arches, reflections baked into glass and paint, empty hidden areas. Fix by options first, and log what you changed.
3. Wheels: `wheels.py`/`wheel_inspect.py` as documented; read the renders.
4. Export: `export.py` → `blender/<car>/<car>.glb`; add the assets to `assets.json`; `cars.json` fields (`wheel_radius`, `wheel_width_*`, `track`, `wheelbase`) from `fits.json`; the `<Name>Body` node in `car.json`. Run the importer, then `viewer --game-shot` to look at the car in the game, and the tests for crates touched.
5. Update `features/car-scanning.md` with anything new about the splat route.

## Closing the loop

At the end of every run, add a final `LOG.md` entry even if nothing went wrong ("run OK, X minutes of training, Y frames, result quality"), so later runs know what normal looks like. Then re-read this file and delete or fix any step that no longer matches what you actually did.

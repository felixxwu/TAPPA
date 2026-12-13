---
name: car-from-video
description: Walk the user through making a game car body from a video of the real car. The user sources the video and hand-models the low-poly mesh in Blender over a Gaussian splat; Claude runs frame extraction, camera solving, splat training and the final texturing from the source frames. Use when the user wants to add or redo a car body from video or a splat. Self-improving: every problem is logged in LOG.md and this file is updated.
---

# car-from-video

Pipeline: **video → frames → camera poses → Gaussian splat (viewed in Blender as a guide, no mesh extracted) → (user models low-poly over it) → texture from the source frames → game glb.**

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

There is **no extracted mesh**. The user models over the splat itself, so what I deliver is a splat in Blender plus cameras in the same space. Ask the user once for the car's **real length in metres** (and wheelbase or tyre radius if known). Work dir: `/tmp/splat-<car>` (or the user's choice). Skip any stage whose output exists.

1. **Frames**: `ffmpeg -vf fps=<n>` to `frames/` (aim for 300–800 sharp frames; drop blurry ones).
2. **Poses**: COLMAP on the frames (the background pins the cameras). Undistort to pinhole.
3. **Train the splat** on the frames and poses. Keep the `.ply`.
4. **Normalise the space**, applying the one transform to the splat AND the cameras: fit the ground plane and make it z=0 with +z up, orient the car's long axis along +Y with the nose toward +Y, centre it midway between the axles, scale so its length matches the real length. Estimate from the splat's points (largest dense cluster, ground by plane fit); confirm by looking at renders from the front, side and top and fix by eye if wrong.
5. **Convert the cameras** to the format `tools/car_scan/cameras.py` reads (`<frame>.jpg` → `translation`, `rotation_xyzw`, `intrinsics_columns`, ARKit-style axes: camera looks down −Z, +Y up), in the normalised space. Write this as `tools/car_splat/colmap_to_poses.py`.
6. **Set up Blender** (`model.blend`): the splat visible as the guide (a Gaussian-splat import add-on such as KIRI's 3DGS Render, or failing that a point-cloud import of the splat centres coloured by their colour), an empty collection named `Body` for the user's mesh, and the cameras imported with their frames as background images so the user can snap to a real photo. Tell the user the file path and how to see the splat.

**Alignment check before handing over:** with two cameras and their frames as backgrounds, the splat must line up with the photo. Also render the splat from the side and check the wheelbase and length against the real figures. Log any mismatch.

## Phase 3 — the user models the low-poly body

Hand over with these constraints in plain words:

- Model the body **over the splat without moving or scaling the splat, the cameras or the axes**. Mirror modifier is fine (texturing applies modifiers).
- A few hundred to ~1000 triangles.
- Wheel arches either left for the texturing step to cut, or modelled in.
- Save into `model.blend` and tell me the body object's name.

## Phase 4 — automatic texturing and export (Claude runs it)

The existing `tools/car_scan/texture.py` expects a scan mesh and its custom properties. The splat route has none, so write `tools/car_splat/texture_frames.py`, reusing `tools/car_scan/texturing.py`:

- **Occlusion** is checked against the low-poly body itself: call `texturing.paint_from_video` with the body mesh as `scan_me` (it only uses it for each camera's depth, via `surface_points`) and an identity `to_usd`.
- **Wheels**: no scan to find tyre contacts in. Take wheel centres, radius and width from the user's model (arch openings) or from measurements on the splat's side renders, and pass them to `texturing.cut_wheels`. Log how they were obtained.
- Glass, paint fill, plate blanking and the atlas as in `texturing.texture`; the part that bakes from a scan texture (`colour_from_scan`) is not used.
- Frames come from phase 2. Always use the frames for colour, never the splat's own colours (blurry, baked reflections).

Then:

1. Render `preview.py`; read the PNGs. Check smearing at silhouettes and arches, reflections baked into glass and paint, empty hidden areas. Fix by options first, and log what you changed.
2. Wheels: `wheels.py` also needs a scan, so for now build wheels by hand from the frames or reuse a shared tyre (see `features/wheel-customization.md`); log what you chose.
3. Export: `export.py` → `blender/<car>/<car>.glb`; add assets to `assets.json`; `cars.json` fields (`wheel_radius`, `wheel_width_*`, `track`, `wheelbase`); the `<Name>Body` node in `car.json`. Run the importer, then `viewer --game-shot` to look at the car in the game, and the tests for crates touched.
4. Update `features/car-scanning.md` with anything new about the splat route.

## Closing the loop

At the end of every run, add a final `LOG.md` entry even if nothing went wrong ("run OK, X minutes of training, Y frames, result quality"), so later runs know what normal looks like. Then re-read this file and delete or fix any step that no longer matches what you actually did.

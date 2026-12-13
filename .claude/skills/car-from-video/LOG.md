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

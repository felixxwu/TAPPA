# car-from-video log

Newest at the bottom. One entry per problem or run: **date · car · phase · symptom · cause · fix · skill/script changed?**
Read this before every run; append to it whenever something goes wrong or is learned.

## 2026-12-13 · (none yet) · setup
The skill was written from the existing Object Capture pipeline (`tools/car_scan`, `features/car-scanning.md`) and has not been run. Untested guesses to confirm on the first run, and to correct here:
- which splat trainer works on the user's machine (Brush / OpenSplat / Nerfstudio);
- which reference-mesh extraction gives a surface good enough to model over (2DGS, SuGaR, TSDF);
- `tools/car_splat/colmap_to_poses.py` does not exist yet; the axis conventions in phase 2 step 4 are unverified;
- whether `texturing.paint_from_video` (occlusion checked against the reference mesh depth) behaves with a mesh extracted from a splat.

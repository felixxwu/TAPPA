# Builds the Blender modelling scene for a car from its car-space splat PLY: a locked splat at identity, an empty Body collection with a ground outline of the car's length and width, and a front view.
import argparse
import math
import sys
from pathlib import Path

import addon_utils
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

ADDON = Path.home() / "Library/Application Support/Blender/5.2/extensions/user_default/dgs_render_by_kiri_engine"
APPEND = ADDON / "assets/3DGS Render APPEND V5.blend"
NODE_GROUPS = ["KIRI_3DGS_Render_GN", "KIRI_3DGS_Sorter_GN", "KIRI_3DGS_Adjust_Colour_And_Material", "KIRI_3DGS_Write F_DC_And_Merge"]

parser = argparse.ArgumentParser()
parser.add_argument("ply", type=Path)
parser.add_argument("-o", "--out", type=Path, required=True)
parser.add_argument("--length", type=float, required=True)
parser.add_argument("--width", type=float, required=True)
parser.add_argument("--wheelbase", type=float)
parser.add_argument("--track", type=float)
parser.add_argument("--wheel-radius", type=float)
if "--" not in sys.argv:
    parser.error('run inside Blender after "--", e.g. blender -b --python model_scene.py -- SPLAT.ply -o OUT.blend --length L --width W')
args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:])
arch_args = [args.wheelbase, args.track, args.wheel_radius]
if any(v is not None for v in arch_args) and any(v is None for v in arch_args):
    parser.error("--wheelbase, --track and --wheel-radius must be given together")

if args.out.exists():
    sys.exit(f"{args.out} already exists; pick another --out")

if not APPEND.exists():
    sys.exit(f"KIRI 3DGS Render is not installed at {ADDON}")

for mod in addon_utils.modules():
    if "dgs_render" in mod.__name__:
        addon_utils.enable(mod.__name__, default_set=False, handle_error=lambda e: sys.exit(f"KIRI add-on failed: {e}"))

bpy.context.preferences.use_preferences_save = False
for obj in list(bpy.data.objects):
    bpy.data.objects.remove(obj, do_unlink=True)
with bpy.data.libraries.load(str(APPEND), link=False) as (src, dst):
    dst.node_groups = [n for n in NODE_GROUPS if n in src.node_groups]
    dst.materials = [n for n in ["KIRI_3DGS_Render_Material"] if n in src.materials]

sprops = bpy.context.scene.sna_dgs_scene_properties
sprops.import_face_vert = "Verts"
sprops.import_proxy = True
sprops.import_uv = False
bpy.ops.sna.dgs_render_import_ply_e0a3a(filepath=str(args.ply))

splat = bpy.data.objects[args.ply.stem]
proxies = [o for o in bpy.data.objects if o.get("is_gaussian_splat")]
for o in [splat] + proxies:
    o.matrix_world = Matrix.Identity(4)
    o.hide_select = True
    o.lock_location = (True, True, True)
    o.lock_rotation = (True, True, True)
    o.lock_scale = (True, True, True)

corners = np.array(splat.bound_box)
lo, hi = corners.min(axis=0), corners.max(axis=0)
centre = (lo + hi) / 2

bpy.context.scene.collection.children.link(bpy.data.collections.new("Body"))
guides = bpy.data.collections.new("Guides")
bpy.context.scene.collection.children.link(guides)
x0, x1 = centre[0] - args.width / 2, centre[0] + args.width / 2
y0, y1 = centre[1] - args.length / 2, centre[1] + args.length / 2
outline = bpy.data.meshes.new("Body_Outline")
outline.from_pydata([(x0, y0, 0.0), (x1, y0, 0.0), (x1, y1, 0.0), (x0, y1, 0.0)], [(0, 1), (1, 2), (2, 3), (3, 0)], [])
guides.objects.link(bpy.data.objects.new("Body_Outline", outline))

def arch_guide(name, y, z, radius, segments=24):
    verts = [(0.0, y + radius * math.cos(a), z + radius * math.sin(a)) for a in (2 * math.pi * i / segments for i in range(segments))]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [(i, (i + 1) % segments) for i in range(segments)], [])
    return bpy.data.objects.new(name, mesh)

if args.wheelbase is not None:
    radius = args.wheel_radius + 0.035
    hubs = {"FL": (-args.track / 2, args.wheelbase / 2), "FR": (args.track / 2, args.wheelbase / 2),
        "RL": (-args.track / 2, -args.wheelbase / 2), "RR": (args.track / 2, -args.wheelbase / 2)}
    for corner, (x, y) in hubs.items():
        arch = arch_guide("Arch_" + corner, y, args.wheel_radius, radius)
        arch.location.x = x
        guides.objects.link(arch)

for screen in bpy.data.screens:
    for area in screen.areas:
        if area.type == "VIEW_3D":
            r3d = area.spaces.active.region_3d
            r3d.view_perspective = "ORTHO"
            r3d.view_location = Vector(centre.tolist())
            r3d.view_distance = 2 * args.length
            r3d.view_rotation = Euler((math.pi / 2, 0, math.pi)).to_quaternion()

args.out.parent.mkdir(parents=True, exist_ok=True)
bpy.ops.wm.save_as_mainfile(filepath=str(args.out))
print("saved", args.out, "splat", splat.name, "proxies", [p.name for p in proxies], "bbox", lo.round(3).tolist(), hi.round(3).tolist())

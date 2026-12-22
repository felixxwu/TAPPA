# Bakes a hand-modelled low-poly car body's colour from its posed video frames, for cars with no scan to take colour from.
import sys, os, re, json, argparse, subprocess, collections, glob
import numpy as np
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.append(os.path.join(HERE, '..', 'car_scan'))
import cameras

W, H = 640, 360
LUMA = np.array([0.299, 0.587, 0.114], np.float32)

def decode(path, pix_fmt, shape):
    out = subprocess.run(['ffmpeg', '-v', 'error', '-i', path, '-vf', f'scale={W}:{H}', '-pix_fmt', pix_fmt, '-f', 'rawvideo', '-'],
        capture_output=True, check=True).stdout
    return np.frombuffer(out, np.uint8).reshape(shape)

def sharpness(gray):
    lap = -4 * gray[1:-1, 1:-1] + gray[:-2, 1:-1] + gray[2:, 1:-1] + gray[1:-1, :-2] + gray[1:-1, 2:]
    return lap.var()

def weighted_median(values, weights):
    order = np.argsort(values, axis=0)
    v = np.take_along_axis(values, order, axis=0)
    w = np.take_along_axis(np.broadcast_to(weights[:, :, None], values.shape), order, axis=0)
    cum = np.cumsum(w, axis=0)
    idx = np.minimum((cum < 0.5 * cum[-1:]).sum(0), len(values) - 1)
    out = np.take_along_axis(v, idx[None], axis=0)[0]
    return np.where(cum[-1] > 0, out, 0)

def dense_surface(me, spacing=0.015):
    # Fills every triangle with points closer together than a frame's pixels, so no camera sees through the body.
    co = np.empty(len(me.vertices) * 3, np.float32); me.vertices.foreach_get('co', co); co = co.reshape(-1, 3)
    me.calc_loop_triangles()
    tri = np.empty(len(me.loop_triangles) * 3, np.int32); me.loop_triangles.foreach_get('vertices', tri)
    out = []
    for t in co[tri.reshape(-1, 3)]:
        n = max(1, int(np.ceil(np.linalg.norm(t - np.roll(t, 1, axis=0), axis=1).max() / spacing)))
        i, j = np.mgrid[0:n + 1, 0:n + 1]
        inside = i + j <= n
        i, j = i[inside], j[inside]
        out.append(np.c_[i, j, n - i - j] / n @ t)
    return np.concatenate(out)

def depth_image(surface, pose, size):
    w, h = size
    u, v, z, ok = cameras.project(surface, pose, size)
    depth = np.full((h, w), np.inf, np.float32); np.minimum.at(depth, (v[ok], u[ok]), z[ok])
    return np.minimum.reduce([np.pad(depth, 1, constant_values=np.inf)[1 + a:1 + a + h, 1 + b:1 + b + w] for a in (-1, 0, 1) for b in (-1, 0, 1)])

def depth_tolerance(z, facing, pose, w):
    # A surface seen edge-on changes depth a lot between neighbouring pixels, so it needs more slack before it counts as hidden.
    K = pose['intrinsics_columns']
    pixel = z * 2 * K[2][0] / (K[0][0] * w)
    cos = np.clip(facing, 0.1, 1)
    return 0.05 + 2 * pixel * np.sqrt(1 - cos ** 2) / cos

def sample_frames(points, normals, surface, frames, combine='median', chunk=20000):
    normals = normals / (np.linalg.norm(normals, axis=1, keepdims=True) + 1e-9)
    colour = np.zeros((len(points), 3), np.float32); total = np.zeros(len(points))
    depths = [depth_image(surface, pose, keep.shape[::-1]) for pose, _, keep in frames]
    for start in range(0, len(points), chunk):
        P, N = points[start:start + chunk], normals[start:start + chunk]
        vals, wts = [], []
        for (pose, rgb, keep), depth in zip(frames, depths):
            h, w_px = keep.shape
            u, v, z, ok = cameras.project(P, pose, (w_px, h))
            u, v = u.clip(0, w_px - 1), v.clip(0, h - 1)
            to_cam = pose['translation'] - P
            facing = (N * to_cam).sum(1) / np.linalg.norm(to_cam, axis=1)
            visible = ok & keep[v, u] & (z <= depth[v, u] + depth_tolerance(z, facing, pose, w_px))
            wts.append(np.where(visible, np.clip(facing, 0, 1) ** 4, 0))
            vals.append(rgb[v, u].astype(np.float32) / 255)
        vals, wts = np.array(vals), np.array(wts)
        sums = wts.sum(0)
        if combine == 'median':
            part = weighted_median(vals, wts)
        else:
            part = (wts[:, :, None] * vals).sum(0) / np.maximum(sums, 1e-9)[:, None]
        colour[start:start + chunk] = part; total[start:start + chunk] = sums
    return colour, total

def parse_skip(text):
    match = re.fullmatch(r'(\d+)(?:-(\d+))?', text)
    first, last = (int(match[1]), int(match[2] or match[1])) if match else (1, 0)
    if first > last: raise SystemExit(f'--skip-frames needs A or A-B with A <= B, got {text!r}')
    return first, last

def car_space_points(points, matrix):
    return (np.c_[points, np.ones(len(points))] @ np.asarray(matrix, float).T)[:, :3]

def tyre_space_masks(centroids, wheelbase, track, wheel_radius, wheel_width):
    hubs = {'FL': (-track / 2, wheelbase / 2), 'FR': (track / 2, wheelbase / 2), 'RL': (-track / 2, -wheelbase / 2), 'RR': (track / 2, -wheelbase / 2)}
    radius = wheel_radius + 0.015
    masks = {}
    for corner, (x, y) in hubs.items():
        across = (centroids[:, 1] - y) ** 2 + (centroids[:, 2] - wheel_radius) ** 2 <= radius ** 2
        along = np.abs(centroids[:, 0] - x) <= wheel_width / 2
        masks[corner] = across & along
    return masks

def frame_number(name):
    stem = os.path.splitext(name)[0]
    if not stem.isdigit():
        raise SystemExit(f'--skip-frames needs frames named by number, but {name} has no number')
    return int(stem)

def in_ranges(name, ranges):
    if not ranges: return False
    number = frame_number(name)
    return any(a <= number <= b for a, b in map(parse_skip, ranges))

def load_frames(poses, frames_dir, masks_dir, skip, blur_drop):
    wanted = [n for n in sorted(poses) if not in_ranges(n, skip)]
    names = [n for n in wanted if os.path.exists(os.path.join(frames_dir, n))]
    if not names: raise SystemExit(f'none of the {len(poses)} posed frames are left to use in {frames_dir}')
    if len(names) < len(wanted):
        print('WARNING: %d of %d posed frames are missing from %s, e.g. %s' % (len(wanted) - len(names), len(poses), frames_dir,
            next(n for n in wanted if n not in names)))
    unmasked = [n for n in names if masks_dir and not os.path.exists(os.path.join(masks_dir, n))]
    if unmasked: raise SystemExit(f'{len(unmasked)} frames have no mask in {masks_dir}, e.g. {unmasked[0]}')
    rgb = [decode(os.path.join(frames_dir, n), 'rgb24', (H, W, 3)) for n in names]
    keep = [decode(os.path.join(masks_dir, n), 'gray', (H, W)) > 127 if masks_dir else np.ones((H, W), bool) for n in names]
    sharp = np.array([sharpness(r.astype(np.float32) @ LUMA) for r in rgb])
    sharp_enough = np.ones(len(names), bool) if blur_drop <= 0 else sharp >= np.quantile(sharp, blur_drop)
    print('FRAMES %d used of %d posed (%d skipped, %d blurry dropped)' % (sharp_enough.sum(), len(poses),
        len(poses) - len(wanted), (~sharp_enough).sum()))
    return [(poses[n], r, k) for n, r, k, ok in zip(names, rgb, keep, sharp_enough) if ok]

def paint_rules(normal, covered, quality, col, slot_index, names, glass):
    def named(prefix):
        return covered & np.array([n.lower().startswith(prefix) for n in names], bool)[slot_index]
    glass_mat, paint_named = named('glass'), named('paint')
    body = covered & ~glass & ~glass_mat & (quality > 0)
    side = body & (np.abs(normal[:, 2]) < 0.5)
    if not side.any(): side = body
    if not side.any(): raise SystemExit('the video saw no body texels to take the paint colour from')
    best = side & (quality >= np.quantile(quality[side], 0.75))
    paint_rgb = np.median(col[best], axis=0)
    paint = paint_named & ~glass_mat
    print('PAINT %.0f%% Paint material, %.0f%% Glass material; paint RGB %s' % (
        *(100 * x.sum() / covered.sum() for x in (paint_named, glass_mat)), np.round(paint_rgb, 3)))
    return paint, glass_mat, paint_rgb

def main():
    import bpy
    import texturing
    ap = argparse.ArgumentParser(prog='texture_frames.py')
    ap.add_argument('out')
    ap.add_argument('--body', required=True, help='the hand-made low-poly body object (car space, metres)')
    ap.add_argument('--poses', required=True, help='poses JSON from colmap_to_poses.py, in car space')
    ap.add_argument('--frames', required=True, help='directory of undistorted frames named as in the poses')
    ap.add_argument('--masks', help='directory of masks with the same names: white keeps a pixel, black ignores it')
    ap.add_argument('--skip-frames', action='append', default=[], help='frame numbers to leave out, as A-B (inclusive); repeatable')
    ap.add_argument('--blur-drop', type=float, default=0.15, help='share of the blurriest frames to leave out (0 keeps all)')
    ap.add_argument('--combine', choices=('median', 'mean'), default='median')
    ap.add_argument('--poor-weight', type=float, default=0.5, help='texels seen with less total weight than this take their mirror image')
    ap.add_argument('--no-mirror', action='store_true')
    ap.add_argument('--wheel-values', help='fits.json (wheels.py format) with the wheel centres and radius')
    ap.add_argument('--cut-inner', type=float, default=0.55)
    ap.add_argument('--no-cut', action='store_true', help='the body already has its wheel arches modelled')
    ap.add_argument('--wheelbase', type=float, help='car-space wheelbase in metres; with --track and --wheel-radius, warns about faces inside the tyres')
    ap.add_argument('--track', type=float)
    ap.add_argument('--wheel-radius', type=float)
    ap.add_argument('--wheel-width', type=float, default=0.2)
    ap.add_argument('--glass-min-z', type=float, default=0.8)
    ap.add_argument('--tex-size', type=int, default=1024)
    ap.add_argument('--force', action='store_true', help='overwrite the car_body files already in OUT')
    if '--' not in sys.argv:
        ap.error('run inside Blender after "--", e.g. blender -b --python texture_frames.py -- OUT --body ... --poses ... --frames ...')
    args = ap.parse_args(sys.argv[sys.argv.index('--') + 1:])
    if not args.no_cut and not args.wheel_values:
        ap.error('give --wheel-values (a fits.json) or --no-cut')
    tyre_args = [args.wheelbase, args.track, args.wheel_radius]
    if any(v is not None for v in tyre_args) and any(v is None for v in tyre_args):
        ap.error('--wheelbase, --track and --wheel-radius must be given together')
    existing = sorted(os.path.basename(p) for p in glob.glob(os.path.join(args.out, 'car_body*')))
    if existing and not args.force:
        ap.error(f'{args.out} already has {", ".join(existing)}; pass --force to overwrite them (hand edits are lost)')
    src = bpy.data.objects.get(args.body)
    if src is None: ap.error(f'no object named {args.body!r} in this .blend')
    skip = args.skip_frames
    os.makedirs(args.out, exist_ok=True)

    for items, name in ((bpy.data.objects, 'car_body'), (bpy.data.images, 'car_body_texture')):
        if name in items: items[name].name = name + '_source'
    low = bpy.data.objects.new('car_body', bpy.data.meshes.new_from_object(src.evaluated_get(bpy.context.evaluated_depsgraph_get())))
    coords = np.empty(len(low.data.vertices) * 3, np.float32)
    low.data.vertices.foreach_get('co', coords)
    low.data.vertices.foreach_set('co', car_space_points(coords.reshape(-1, 3), src.matrix_world).astype(np.float32).ravel())
    low.data.update()
    bpy.context.scene.collection.objects.link(low)
    src.hide_set(True); src.hide_render = True
    bpy.ops.object.select_all(action='DESELECT')
    low.select_set(True); bpy.context.view_layer.objects.active = low
    bpy.ops.object.mode_set(mode='EDIT'); bpy.ops.mesh.select_all(action='SELECT'); bpy.ops.mesh.remove_doubles(threshold=0.001)
    bpy.ops.mesh.quads_convert_to_tris(); bpy.ops.object.mode_set(mode='OBJECT')

    wheels, wheel_radius, cut_radius = {}, 0.0, 0.0
    if args.wheel_values:
        wheels, wheel_radius = texturing.wheels_from_fits(args.wheel_values)
        cut_radius = wheel_radius + 0.05
    print('WHEELS', {k: tuple(round(x, 3) for x in v) for k, v in wheels.items()})
    if not args.no_cut: texturing.cut_wheels(low, wheels, wheel_radius, cut_radius, args.cut_inner)
    texturing.outward(low)
    print('LOW tris', texturing.tris(low))
    centre = [p for p in low.data.polygons if all(abs(low.data.vertices[i].co.x) < 1e-4 for i in p.vertices)]
    if centre:
        print('WARNING: %d faces lie on the x=0 centre plane. Delete the centre cap; use Mirror Clipping/Merge so each side is a clean half. Mirror fill cannot use these faces.' % len(centre))
    if args.wheelbase is not None:
        co = np.array([tuple(v.co) for v in low.data.vertices])
        centroids = np.array([co[list(p.vertices)].mean(0) for p in low.data.polygons])
        for corner, mask in tyre_space_masks(centroids, args.wheelbase, args.track, args.wheel_radius, args.wheel_width).items():
            if mask.any():
                print('WARNING: %d faces inside the %s tyre: model the arch into the side panel outline' % (mask.sum(), corner))

    poses = json.load(open(args.poses))
    frames = load_frames(poses, args.frames, args.masks, skip, args.blur_drop)
    surface = dense_surface(low.data)
    def paint(points, normals):
        return sample_frames(points, normals, surface, frames, args.combine)
    names = [s.material.name if s.material else '' for s in low.material_slots] or ['']
    print('MATERIALS', dict(collections.Counter(names[min(p.material_index, len(names) - 1)] for p in low.data.polygons)))
    texturing.texture(low, None, args.out, wheels, wheel_radius, cut_radius, args.cut_inner, args.glass_min_z,
        tex_size=args.tex_size, paint=paint, mirror_below=None if args.no_mirror else args.poor_weight, rules=paint_rules)

if __name__ == '__main__':
    main()

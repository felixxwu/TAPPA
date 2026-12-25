# Bakes a hand-modelled low-poly car body's colour from its posed video frames.
import sys, os, re, json, argparse, subprocess, collections, concurrent.futures, glob
import numpy as np
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.append(HERE)
import cameras

W, H = 640, 360
DETAIL = 3   # colour is read from frames this many times larger than the ones used to test what is hidden
UP = 0.6   # faces whose normal points up at least this much are part of the car's top
LUMA = np.array([0.299, 0.587, 0.114], np.float32)

def decode(path, pix_fmt, shape):
    out = subprocess.run(['ffmpeg', '-v', 'error', '-i', path, '-vf', f'scale={shape[1]}:{shape[0]}', '-pix_fmt', pix_fmt, '-f', 'rawvideo', '-'],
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

def look(P, N, pose, rgb, keep, depth):
    # The colour this frame gives each point, whether it really sees it, and how squarely the point faces the camera.
    h, w = keep.shape
    u, v, z, ok = cameras.project(P, pose, (w, h))
    u, v = u.clip(0, w - 1), v.clip(0, h - 1)
    to_cam = pose['translation'] - P
    facing = (N * to_cam).sum(1) / np.linalg.norm(to_cam, axis=1)
    visible = ok & (facing > 0) & keep[v, u] & (z <= depth[v, u] + depth_tolerance(z, facing, pose, w))
    if rgb.shape[:2] != keep.shape:
        h, w = rgb.shape[:2]
        u, v, _, _ = cameras.project(P, pose, (w, h))
    return rgb[v.clip(0, h - 1), u.clip(0, w - 1)].astype(np.float32) / 255, visible, facing

def sample_frames(points, normals, surface, frames, combine='median', chunk=20000):
    normals = normals / (np.linalg.norm(normals, axis=1, keepdims=True) + 1e-9)
    colour = np.zeros((len(points), 3), np.float32); total = np.zeros(len(points))
    depths = [depth_image(surface, pose, keep.shape[::-1]) for pose, _, keep, *_ in frames]
    for start in range(0, len(points), chunk):
        P, N = points[start:start + chunk], normals[start:start + chunk]
        vals, wts = [], []
        for (pose, rgb, keep, *_), depth in zip(frames, depths):
            found, visible, facing = look(P, N, pose, rgb, keep, depth)
            wts.append(np.where(visible, np.clip(facing, 0, 1) ** 4, 0))
            vals.append(found)
        vals, wts = np.array(vals), np.array(wts)
        sums = wts.sum(0)
        if combine == 'median':
            part = weighted_median(vals, wts)
        else:
            part = (wts[:, :, None] * vals).sum(0) / np.maximum(sums, 1e-9)[:, None]
        colour[start:start + chunk] = part; total[start:start + chunk] = sums
    return colour, total

def top_panels(faces, normals, crease_deg=15):
    # Numbers each group of up-facing faces that join without a sharp crease (bonnet, roof, glass, boot); other faces get -1.
    group = np.where(normals[:, 2] > UP, np.arange(len(faces)), -1)
    edges = {}
    for f in np.flatnonzero(group >= 0):
        for a, b in zip(faces[f], np.roll(faces[f], 1)): edges.setdefault((min(a, b), max(a, b)), []).append(f)
    for pair in edges.values():
        if len(pair) == 2 and normals[pair[0]] @ normals[pair[1]] > np.cos(np.radians(crease_deg)):
            group[group == group[pair[0]]] = group[pair[1]]
    return group

def sample_panels(points, normals, panel, flat, surface, frames, spread=0.15, glass_saturation=0.2):
    # The top of the car mirrors the sky, and the reflections move with the camera. Glass keeps its reflections, so each
    # pane comes from its best frame and those shot within `spread` metres of it. Paint takes the median of every frame
    # that sees the whole of its flat part (`flat`), which averages the reflections away.
    normals = normals / (np.linalg.norm(normals, axis=1, keepdims=True) + 1e-9)
    n = len(points); colour = np.zeros((n, 3), np.float32); choice = np.full(n, -1); best = np.zeros(n)
    seen, square = np.zeros((len(frames), n, 3), np.uint8), np.zeros((len(frames), n), np.float32)
    ids = np.unique(panel)
    for i, (pose, rgb, keep, *_) in enumerate(frames):
        found, visible, facing = look(points, normals, pose, rgb, keep, depth_image(surface, pose, keep.shape[::-1]))
        visible &= facing > 0.03   # flatter than this, one pixel smears along the whole panel
        seen[i], square[i] = np.round(found * 255), np.where(visible, facing, 0)
        for k in ids:
            at = np.flatnonzero((panel == k) & visible)
            if not len(at): continue
            score = (len(at) / (panel == k).sum()) ** 2 * np.median(facing[at]) * np.exp(-10 * np.median(found[at].min(1)))
            at = at[score > best[at]]
            colour[at] = found[at]; best[at] = score; choice[at] = i
    where = np.array([f[0]['translation'] for f in frames])
    for i in np.unique(choice[choice >= 0]):
        at = np.flatnonzero(choice == i)
        close = np.flatnonzero(np.linalg.norm(where - where[i], axis=1) <= spread)
        colour[at] = weighted_median(seen[np.ix_(close, at)] / np.float32(255), (square[np.ix_(close, at)] > 0).astype(np.float32))
    painted = np.zeros(n, bool)
    for k in np.unique(flat):
        at = np.flatnonzero((flat == k) & (choice >= 0))
        if not len(at): continue
        middle = np.median(colour[at], axis=0)
        if middle.max() - middle.min() < glass_saturation * middle.max(): continue
        whole = np.flatnonzero((square[:, at] > 0).mean(1) > 0.9)
        if not len(whole): continue
        found = weighted_median(seen[np.ix_(whole, at)] / np.float32(255), square[np.ix_(whole, at)])
        ok = square[np.ix_(whole, at)].any(0)
        colour[at[ok]] = found[ok]; painted[at[ok]] = True
    return colour, (choice >= 0).astype(float), choice, painted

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
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        rgb = list(pool.map(lambda n: decode(os.path.join(frames_dir, n), 'rgb24', (H * DETAIL, W * DETAIL, 3)), names))
    keep = [decode(os.path.join(masks_dir, n), 'gray', (H, W)) > 127 if masks_dir else np.ones((H, W), bool) for n in names]
    sharp = np.array([sharpness(r.reshape(H, DETAIL, W, DETAIL, 3).mean((1, 3), dtype=np.float32) @ LUMA) for r in rgb])
    sharp_enough = np.ones(len(names), bool) if blur_drop <= 0 else sharp >= np.quantile(sharp, blur_drop)
    print('FRAMES %d used of %d posed (%d skipped, %d blurry dropped)' % (sharp_enough.sum(), len(poses),
        len(poses) - len(wanted), (~sharp_enough).sum()))
    return [(poses[n], r, k, n) for n, r, k, ok in zip(names, rgb, keep, sharp_enough) if ok]

def glass_faces(covered, slot_index, names):
    glass = covered & np.array([n.lower().startswith('glass') for n in names], bool)[slot_index]
    print('GLASS %.0f%% Glass material' % (100 * glass.sum() / covered.sum()))
    return glass

def main():
    import bpy
    from mathutils import Vector
    from mathutils.bvhtree import BVHTree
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
    ap.add_argument('--top-spread', type=float, default=0.15, help='average the windscreen and rear window over frames shot within this many metres of the best one')
    ap.add_argument('--no-mirror', action='store_true')
    ap.add_argument('--no-plate', action='store_true', help='the filmed car wears no rear number plate, so blank nothing')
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
    faces = np.array([tuple(p.vertices) for p in low.data.polygons])
    face_normals = np.array([tuple(p.normal) for p in low.data.polygons])
    panels, flats = top_panels(faces, face_normals), top_panels(faces, face_normals, crease_deg=3)
    tree = BVHTree.FromPolygons([tuple(v.co) for v in low.data.vertices], faces.tolist())
    def from_video(points, normals):
        colour, weight = sample_frames(points, normals, surface, frames, args.combine)
        face = np.array([tree.find_nearest(Vector(p))[2] for p in points])
        panel = panels[face]
        big = [k for k in np.unique(panel) if k >= 0 and (panel == k).mean() > 0.01]
        top = np.flatnonzero(np.isin(panel, big))
        colour[top], weight[top], choice, painted = sample_panels(points[top], normals[top], panel[top], flats[face[top]], surface, frames, args.top_spread)
        for k in big:
            used, count = np.unique(choice[panel[top] == k], return_counts=True)
            print('TOP PANEL at y %.2f, %d texels, %.0f%% paint from every frame; best frames: ' % (points[panel == k, 1].mean(), (panel == k).sum(), 100 * painted[panel[top] == k].mean()) + ', '.join(
                '%s %.0f%%' % (frames[i][3] if i >= 0 else 'unseen', 100 * c / count.sum()) for i, c in sorted(zip(used, count), key=lambda x: -x[1])[:3]))
        return colour, weight
    names = [s.material.name if s.material else '' for s in low.material_slots] or ['']
    print('MATERIALS', dict(collections.Counter(names[min(p.material_index, len(names) - 1)] for p in low.data.polygons)))
    texturing.texture(low, args.out, args.glass_min_z, from_video, glass_faces,
        mirror_below=None if args.no_mirror else args.poor_weight, has_plate=not args.no_plate, tex_size=args.tex_size)

if __name__ == '__main__':
    main()

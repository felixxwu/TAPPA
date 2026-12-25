# Fits car space (metres, +Z up, +Y nose, origin mid-axle, centre plane x=0) to a trained splat and its COLMAP cameras, and writes car_space.json.
import argparse, itertools, json, sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from colmap_to_poses import quat_matrix, read_images

TYRE_RADIUS = 0.3
LENGTH_PERCENTILES = [0.1, 99.9]
MAX_TURN_DEG = 6


def read_ply(path):
    with open(path, 'rb') as f:
        header = b''
        line = f.readline()
        while line.strip() != b'end_header':
            if not line:
                raise ValueError(f'{path}: no end_header')
            header += line
            line = f.readline()
        header += line
        lines = header.decode().splitlines()
        if not any(l.startswith('format binary_little_endian') for l in lines):
            raise ValueError(f'{path}: only binary little-endian PLY is supported')
        n = int(next(l for l in lines if l.startswith('element vertex')).split()[2])
        if any(l.startswith('property') and l.split()[1] != 'float' for l in lines):
            raise ValueError(f'{path}: every property must be a float')
        props = [l.split()[2] for l in lines if l.startswith('property')]
        data = np.fromfile(f, dtype='<f4', count=n * len(props)).reshape(n, len(props))
    return header, props, data


def write_ply(path, header, data):
    text = ''.join(
        f'element vertex {len(data)}\n' if l.startswith('element vertex') else l + '\n'
        for l in header.decode().splitlines())
    with open(path, 'wb') as f:
        f.write(text.encode())
        np.ascontiguousarray(data, dtype='<f4').tofile(f)


def opacity(data, props):
    return 1 / (1 + np.exp(-data[:, props.index('opacity')].astype(np.float64)))


def half_turn(a):
    n = np.cross(a, np.eye(3)[np.argmin(np.abs(a))])
    n /= np.linalg.norm(n)
    return 2 * np.outer(n, n) - np.eye(3)


def rot_from_to(a, b):
    a = a / np.linalg.norm(a)
    b = b / np.linalg.norm(b)
    v = np.cross(a, b)
    c = a @ b
    if np.linalg.norm(v) < 1e-7:
        return np.eye(3) if c > 0 else half_turn(a)
    K = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]])
    return np.eye(3) + K + K @ K / (1 + c)


def largest_component(points, voxel):
    cells = np.floor((points - points.min(0)) / voxel).astype(np.int64) + 1
    shape = cells.max(0) + 2
    keys = np.ravel_multi_index(cells.T, shape)
    occupied, inverse = np.unique(keys, return_inverse=True)
    n = len(occupied)
    strides = np.array([shape[1] * shape[2], shape[2], 1])
    a, b = [], []
    for o in itertools.product((-1, 0, 1), repeat=3):
        if o <= (0, 0, 0):
            continue
        nk = occupied + int(np.dot(o, strides))
        pos = np.minimum(np.searchsorted(occupied, nk), n - 1)
        hit = np.flatnonzero(occupied[pos] == nk)
        a.append(hit)
        b.append(pos[hit])
    parent = list(range(n))

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for i, j in zip(np.concatenate(a).tolist(), np.concatenate(b).tolist()):
        ri, rj = find(i), find(j)
        if ri != rj:
            parent[max(ri, rj)] = min(ri, rj)
    voxel_root = np.array([find(i) for i in range(n)])
    points_per_voxel = np.bincount(inverse, minlength=n)
    size = np.bincount(voxel_root, weights=points_per_voxel, minlength=n)
    return voxel_root[inverse] == size.argmax()


def fit_ground(centres, xyz, op, ring):
    c0 = centres.mean(0)
    n0 = np.linalg.svd(centres - c0)[2][2]
    h = (xyz - c0) @ n0
    from_centre = np.linalg.norm(xyz - c0 - np.outer(h, n0), axis=1)
    solid = op >= 0.5
    near = solid & (from_centre < ring) & (np.abs(h) < ring)
    if np.median(h[near]) > 0:
        h = -h
    counts, edges = np.histogram(h[near], bins=100, range=(-ring, ring))
    # The floor is the lowest well-filled layer, not the fullest: a polished floor has fewer solid splats than the car.
    k = int(np.argmax(counts >= 0.1 * counts.max()))
    inlier = near & (np.abs(h - (edges[k] + edges[k + 1]) / 2) < 0.03 * ring)
    for tol in (0.03, 0.02, 0.015, 0.01, 0.01):
        g = xyz[inlier].mean(0)
        normal = np.linalg.svd(xyz[inlier] - g, full_matrices=False)[2][2]
        inlier = near & (np.abs((xyz - g) @ normal) < tol * ring)
    up = normal if (c0 - g) @ normal > 0 else -normal
    tilt = np.degrees(np.arccos(min(1.0, abs(up @ n0))))
    return rot_from_to(up, np.array([0.0, 0.0, 1.0])), g, tilt, int(inlier.sum())


def find_axles(Yp, Xp, Zp, s):
    lo, hi = np.percentile(Yp, [1, 99])
    half_width = np.subtract(*np.percentile(Xp, [99, 1])) / 2 * s
    y, z, x = Yp * s, Zp * s, Xp * s
    cand = (z > 0.05) & (z < 0.6) & (np.abs(x) > 0.8 * half_width)
    mid = (lo + hi) / 2 * s
    axles = []
    for name, half in (('rear', cand & (y < mid)), ('front', cand & (y >= mid))):
        ys = y[half]
        if ys.size < 50:
            raise ValueError(f'could not find the {name} axle: only {ys.size} candidate splats')
        origin = ys.min()
        counts = np.bincount(np.floor((ys - origin) / 0.02).astype(int))
        peak = int(counts.argmax())
        if counts[peak] < 50 or counts[peak] < 3 * np.median(counts[counts > 0]):
            raise ValueError(f'could not find the {name} axle: densest 2 cm bin has {counts[peak]} candidate splats')
        centre = origin + (peak + 0.5) * 0.02
        for _ in range(20):
            centre = ys[np.abs(ys - centre) < TYRE_RADIUS].mean()
        axles.append(centre / s)
    return axles[0], axles[1]


def mirror_overlap(across, along, up, cell):
    # Share of occupied cells whose left-right mirror image is occupied too, at the best centre line.
    y, z = (np.floor((v - v.min()) / cell).astype(np.int64) for v in (along, up))
    x = np.floor((across - np.median(across)) / cell).astype(np.int64)
    width = 4 * np.abs(x).max() + 100
    row = (y * (z.max() + 1) + z) * width + width // 2
    cells = np.unique(row + x)
    mirrored = np.unique(row - x)
    return max(np.intersect1d(cells, mirrored + shift, assume_unique=True).size for shift in range(-12, 13)) / cells.size


def straighten(P, d):
    # Turns the nose direction d until the car's left and right sides mirror each other, because a side with more splats pulls the long axis off.
    cell = np.ptp(np.percentile(P[:, :2] @ d, LENGTH_PERCENTILES)) / 100

    def turned(deg):
        c, s = np.cos(np.radians(deg)), np.sin(np.radians(deg))
        return np.array([c * d[0] - s * d[1], s * d[0] + c * d[1]])

    def score(deg):
        y = turned(deg)
        return mirror_overlap(P[:, :2] @ [y[1], -y[0]], P[:, :2] @ y, P[:, 2], cell)

    degs = np.linspace(-MAX_TURN_DEG, MAX_TURN_DEG, 8 * MAX_TURN_DEG + 1)
    scores = np.array([score(deg) for deg in degs])
    best = degs[scores.argmax()]
    near = np.abs(degs - best) <= 1
    a, b, _ = np.polyfit(degs[near] - best, scores[near], 2)
    turn = best + np.clip(-b / (2 * a), -1, 1) if a < 0 else best
    return turned(turn), turn


def camera_centres(images):
    return np.array([-quat_matrix(q).T @ t for _, _, q, t in images])


def main():
    ap = argparse.ArgumentParser(description='Fit car space to a trained splat and its COLMAP cameras.')
    ap.add_argument('splat')
    ap.add_argument('sparse_dir')
    ap.add_argument('--length', type=float, required=True, help='published car length in metres')
    ap.add_argument('--front-frame', help='frame name (e.g. 00274) whose camera is in front of the car, so the nose points at it')
    ap.add_argument('--wheelbase', type=float, help='expected wheelbase in metres; warns if the detected one is more than 5%% off')
    ap.add_argument('-o', '--out', required=True)
    args = ap.parse_args()
    if args.length <= 0:
        raise SystemExit('--length must be positive')
    if args.front_frame is None:
        raise SystemExit('pass --front-frame NAME: a frame showing the front of the car, the only way the nose is set')

    images = read_images(f'{args.sparse_dir}/images.bin')
    centres = camera_centres(images)
    c0 = centres.mean(0)
    vt = np.linalg.svd(centres - c0)[2]
    in_plane = (centres - c0) - np.outer((centres - c0) @ vt[2], vt[2])
    ring = np.linalg.norm(in_plane, axis=1).mean()

    _, props, data = read_ply(args.splat)
    col = {n: i for i, n in enumerate(props)}
    xyz = data[:, [col['x'], col['y'], col['z']]].astype(np.float64)
    op = opacity(data, props)
    del data

    rot, gm, tilt, n_floor = fit_ground(centres, xyz, op, ring)
    T = (xyz - gm) @ rot.T

    above = np.flatnonzero((op >= 0.3) & (T[:, 2] > 0.025 * ring))
    car_idx = above[largest_component(T[above], 0.035 * ring)]
    P = T[car_idx]
    c = P[:, :2].mean(0)
    vals, vecs = np.linalg.eigh(np.cov((P[:, :2] - c).T))
    d = vecs[:, 1]

    frame = Path(args.front_frame).stem
    hits = [i for i, (name, *_) in enumerate(images) if Path(name).stem == frame]
    if not hits:
        raise SystemExit(f'frame {args.front_frame!r} is not in {args.sparse_dir}/images.bin')
    cam_xy = ((centres[hits[0]] - gm) @ rot.T)[:2] - c
    cos = cam_xy @ d / np.linalg.norm(cam_xy)
    if abs(cos) < 0.5:
        raise SystemExit(f'frame {frame} is beside the car, not in front of or behind it; pick a frame from an end')
    if cos < 0:
        d = -d
    d, turn = straighten(P, d)
    Yrow = d
    Xrow = np.array([d[1], -d[0]])

    Yp = P[:, :2] @ Yrow
    Xp = P[:, :2] @ Xrow
    lo, hi = np.percentile(Yp, LENGTH_PERCENTILES)
    s = args.length / (hi - lo)
    try:
        yr, yf = find_axles(Yp, Xp, P[:, 2], s)
    except ValueError as e:
        raise SystemExit(str(e))
    Ymid = (yr + yf) / 2
    xlo, xhi = np.percentile(Xp, [1, 99])
    Xmid = (xlo + xhi) / 2

    Q = np.array([[Xrow[0], Xrow[1], 0.0], [Yrow[0], Yrow[1], 0.0], [0.0, 0.0, 1.0]])
    A = s * Q @ rot
    t = -A @ gm - s * np.array([Xmid, Ymid, 0.0])
    M = np.eye(4)
    M[:3, :3] = A
    M[:3, 3] = t

    car = s * (P @ Q.T) - s * np.array([Xmid, Ymid, 0.0])
    width = np.subtract(*np.percentile(car[:, 0], [99, 1]))
    height = np.subtract(*np.percentile(car[:, 2], [99, 1]))
    wheelbase = s * (yf - yr)
    if args.wheelbase and abs(wheelbase - args.wheelbase) > 0.05 * args.wheelbase:
        print(f'warning: wheelbase {wheelbase:.3f} m is more than 5% from --wheelbase {args.wheelbase:.3f} m', file=sys.stderr)

    notes = (f'Floor fit ({n_floor} splats, {tilt:.1f} deg from the camera orbit plane), up points from the floor to the cameras. '
             f'Nose points at frame {frame}, turned {turn:.1f} deg from the long axis so left and right mirror each other. Mid-axle origin, centre plane x=0. '
             f'Scale {s:.5f} m per COLMAP unit from the 0.1-99.9% length of the car cluster ({len(car_idx)} splats). '
             f'Measured: width {width:.3f}, height {height:.3f}, wheelbase {wheelbase:.3f}.')
    out = {'colmap_to_car': M.reshape(-1).tolist(), 'units': 'm', 'length_m': args.length, 'notes': notes}
    Path(args.out).write_text(json.dumps(out, indent=1))
    print(notes)
    print(f'ring radius {ring:.3f} COLMAP units, car cluster {len(car_idx)} splats, scale {s:.5f}')
    print(f'width {width:.3f} m, height {height:.3f} m, wheelbase {wheelbase:.3f} m')
    print('wrote', args.out)


if __name__ == '__main__':
    main()

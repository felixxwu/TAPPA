# Crops a trained splat to the car and the ground under its tyres, moving the kept splats into car space (metres, +Z up, +Y nose).
import argparse, json, sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from car_space import largest_component, opacity, read_ply, write_ply

C1 = 0.4886025119029199
C2 = [1.0925484305920792, -1.0925484305920792, 0.31539156525252005, -1.0925484305920792, 0.5462742152960396]
C3 = [-0.5900435899266435, 2.890611442640554, -0.4570457994644658, 0.3731763325901154,
      -0.4570457994644658, 1.445305721320277, -0.5900435899266435]
SH_BANDS = {1: slice(0, 3), 2: slice(3, 8), 3: slice(8, 15)}
DISC_Z = (-0.03, 0.02)
MAX_GAP_IN_CAR = 0.1


def sh_band(v, l):
    x, y, z = v[:, 0], v[:, 1], v[:, 2]
    if l == 1:
        return np.stack([-C1 * y, C1 * z, -C1 * x], 1)
    if l == 2:
        return np.stack([C2[0] * x * y, C2[1] * y * z, C2[2] * (2 * z * z - x * x - y * y),
                         C2[3] * x * z, C2[4] * (x * x - y * y)], 1)
    return np.stack([C3[0] * y * (3 * x * x - y * y), C3[1] * x * y * z, C3[2] * y * (4 * z * z - x * x - y * y),
                     C3[3] * z * (2 * z * z - 3 * x * x - 3 * y * y), C3[4] * x * (4 * z * z - x * x - y * y),
                     C3[5] * z * (x * x - y * y), C3[6] * x * (x * x - 3 * y * y)], 1)


def sh_rotation(R, l, dirs):
    D, *_ = np.linalg.lstsq(sh_band(dirs, l), sh_band(dirs @ R, l), rcond=None)
    err = np.abs(sh_band(dirs, l) @ D - sh_band(dirs @ R, l)).max()
    if err > 1e-5:
        raise ValueError(f'SH degree {l} does not rotate exactly (error {err:g})')
    return D


def quat_from_matrix(R):
    t = np.trace(R)
    if t > 0:
        s = np.sqrt(t + 1) * 2
        return np.array([0.25 * s, (R[2, 1] - R[1, 2]) / s, (R[0, 2] - R[2, 0]) / s, (R[1, 0] - R[0, 1]) / s])
    i = int(np.argmax(np.diag(R)))
    j, k = (i + 1) % 3, (i + 2) % 3
    s = np.sqrt(1 + R[i, i] - R[j, j] - R[k, k]) * 2
    q = np.empty(4)
    q[0] = (R[k, j] - R[j, k]) / s
    q[i + 1] = 0.25 * s
    q[j + 1] = (R[j, i] + R[i, j]) / s
    q[k + 1] = (R[k, i] + R[i, k]) / s
    return q


def quat_mul(a, b):
    aw, ax, ay, az = np.moveaxis(a, -1, 0)
    bw, bx, by, bz = np.moveaxis(b, -1, 0)
    return np.stack([aw * bw - ax * bx - ay * by - az * bz,
                     aw * bx + ax * bw + ay * bz - az * by,
                     aw * by - ax * bz + ay * bw + az * bx,
                     aw * bz + ax * by - ay * bx + az * bw], -1)


def keep_mask(xyz, op, box, hubs, disc_radius, min_opacity):
    lo, hi = box
    inside = np.all((xyz >= lo) & (xyz <= hi), axis=1)
    on_ground = (xyz[:, 2] >= DISC_Z[0]) & (xyz[:, 2] <= DISC_Z[1])
    near = np.zeros(len(xyz), bool)
    for hx, hy in hubs:
        near |= np.hypot(xyz[:, 0] - hx, xyz[:, 1] - hy) <= disc_radius
    return (op >= min_opacity) & (inside | (on_ground & near))


def hubs_from_car(car_xyz):
    low = car_xyz[car_xyz[:, 2] < 0.2]
    hubs = []
    for sx in (1, -1):
        for sy in (1, -1):
            q = low[(np.sign(low[:, 0]) == sx) & (np.sign(low[:, 1]) == sy)]
            if not len(q):
                raise ValueError(f'no car splats near the ground at the {"front" if sy > 0 else "rear"} tyre with x {"> 0" if sx > 0 else "< 0"}; pass --hubs')
            hubs.append((float(np.median(q[:, 0])), float(np.median(q[:, 1]))))
    return hubs


def rest_columns(props):
    names = sorted((p for p in props if p.startswith('f_rest_')), key=lambda p: int(p[len('f_rest_'):]))
    if len(names) not in (0, 9, 24, 45):
        raise ValueError(f'{len(names)} f_rest properties do not make a whole spherical-harmonic degree')
    return [props.index(p) for p in names]


def rotate_rest(coef, R):
    dirs = np.random.default_rng(0).normal(size=(4000, 3))
    dirs /= np.linalg.norm(dirs, axis=1, keepdims=True)
    coef = coef.astype(np.float64).reshape(len(coef), 3, -1)
    for l, band in SH_BANDS.items():
        if band.stop <= coef.shape[2]:
            coef[:, :, band] = coef[:, :, band] @ sh_rotation(R, l, dirs).T
    return coef.reshape(len(coef), -1)


def main():
    ap = argparse.ArgumentParser(description='Crop a trained splat to the car in car space.')
    ap.add_argument('splat')
    ap.add_argument('car_space')
    ap.add_argument('-o', '--out', required=True)
    ap.add_argument('--margin', type=float, default=0.1, help='metres of room kept around the car box')
    ap.add_argument('--min-opacity', type=float, default=0.05)
    ap.add_argument('--disc-radius', type=float, default=0.35, help='metres of ground kept around each tyre')
    ap.add_argument('--hubs', type=float, nargs=8, metavar='X_Y',
                    help='four tyre centres x1 y1 x2 y2 x3 y3 x4 y4 in car space; measured from the car if omitted')
    args = ap.parse_args()
    if Path(args.out).resolve() == Path(args.splat).resolve():
        ap.error('-o must not be the input splat; the crop would overwrite it')

    M = np.array(json.loads(Path(args.car_space).read_text())['colmap_to_car']).reshape(4, 4)
    A, t = M[:3, :3], M[:3, 3]
    s = np.linalg.norm(A[0])
    Rn = A / s
    q_rot = quat_from_matrix(Rn)

    header, props, data = read_ply(args.splat)
    col = {n: i for i, n in enumerate(props)}
    op = opacity(data, props)
    keep0 = op >= args.min_opacity
    data = data[keep0]
    op = op[keep0]
    ix = [col['x'], col['y'], col['z']]
    xyz = data[:, ix].astype(np.float64) @ A.T + t

    car_sel = (op >= 0.3) & (xyz[:, 2] > 0.08)
    cars = np.flatnonzero(car_sel)
    if not len(cars):
        raise ValueError('no solid splats above the ground; check that car_space.json belongs to this splat')
    car = cars[largest_component(xyz[cars], MAX_GAP_IN_CAR)]
    C = xyz[car]
    lo = np.percentile(C, 0.5, axis=0)
    hi = np.percentile(C, 99.5, axis=0)
    box = (np.array([lo[0] - args.margin, lo[1] - args.margin, 0.02]),
           np.array([hi[0] + args.margin, hi[1] + args.margin, hi[2] + args.margin]))

    hubs = [(args.hubs[i], args.hubs[i + 1]) for i in range(0, 8, 2)] if args.hubs else hubs_from_car(C)
    keep = keep_mask(xyz, op, box, hubs, args.disc_radius, args.min_opacity)

    out = data[keep]
    p = xyz[keep]
    out[:, ix] = p
    out[:, [col['rot_0'], col['rot_1'], col['rot_2'], col['rot_3']]] = quat_mul(q_rot, out[:, [col['rot_0'], col['rot_1'], col['rot_2'], col['rot_3']]].astype(np.float64))
    sc = [col['scale_0'], col['scale_1'], col['scale_2']]
    out[:, sc] += np.log(s)
    rest = rest_columns(props)
    if rest:
        out[:, rest] = rotate_rest(out[:, rest], Rn)

    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    write_ply(args.out, header, out)
    print(f'car cluster {len(car)} splats; box x {box[0][0]:.3f}..{box[1][0]:.3f}, y {box[0][1]:.3f}..{box[1][1]:.3f}, z {box[0][2]:.3f}..{box[1][2]:.3f}')
    print('hubs ' + ', '.join(f'({x:.3f}, {y:.3f})' for x, y in hubs))
    print(f'kept {len(out)} splats -> {args.out}')


if __name__ == '__main__':
    try:
        main()
    except ValueError as e:
        sys.exit(f'error: {e}')

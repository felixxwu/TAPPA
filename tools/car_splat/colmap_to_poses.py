# Turns a COLMAP sparse model into the camera poses texturing reads, placed in car space (metres, +Z up) with the ARKit-style axes cameras.py expects.
import json, struct, sys
import numpy as np

FLIP = np.diag([1., -1., -1.])

def quat_matrix(q):
    w, x, y, z = q
    return np.array([[1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)],
                     [2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)],
                     [2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)]])

def quat_xyzw(R):
    t = np.trace(R)
    if t >= max(R[0, 0], R[1, 1], R[2, 2]):
        s = 2 * np.sqrt(1 + t)
        q = [0.25 * s, (R[2, 1] - R[1, 2]) / s, (R[0, 2] - R[2, 0]) / s, (R[1, 0] - R[0, 1]) / s]
    elif R[0, 0] >= R[1, 1] and R[0, 0] >= R[2, 2]:
        s = 2 * np.sqrt(1 + R[0, 0] - R[1, 1] - R[2, 2])
        q = [(R[2, 1] - R[1, 2]) / s, 0.25 * s, (R[0, 1] + R[1, 0]) / s, (R[0, 2] + R[2, 0]) / s]
    elif R[1, 1] >= R[2, 2]:
        s = 2 * np.sqrt(1 + R[1, 1] - R[0, 0] - R[2, 2])
        q = [(R[0, 2] - R[2, 0]) / s, (R[0, 1] + R[1, 0]) / s, 0.25 * s, (R[1, 2] + R[2, 1]) / s]
    else:
        s = 2 * np.sqrt(1 + R[2, 2] - R[0, 0] - R[1, 1])
        q = [(R[1, 0] - R[0, 1]) / s, (R[0, 2] + R[2, 0]) / s, (R[1, 2] + R[2, 1]) / s, 0.25 * s]
    w, x, y, z = np.array(q) * (1 if q[0] >= 0 else -1)
    return np.array([x, y, z, w]) / np.linalg.norm([x, y, z, w])

def read_cameras(path):
    cams = {}
    with open(path, 'rb') as f:
        for _ in range(struct.unpack('<Q', f.read(8))[0]):
            cam_id, model, w, h = struct.unpack('<IiQQ', f.read(24))
            n = {0: 3, 1: 4}.get(model)
            if n is None:
                raise ValueError(f'camera {cam_id} uses COLMAP model {model}, not a pinhole: pass the undistorted model (undist/sparse)')
            p = struct.unpack(f'<{n}d', f.read(8 * n))
            fx, fy, cx, cy = (p[0], p[0], p[1], p[2]) if n == 3 else p
            cams[cam_id] = (w, h, fx, fy, cx, cy)
    return cams

def read_images(path):
    images = []
    with open(path, 'rb') as f:
        for _ in range(struct.unpack('<Q', f.read(8))[0]):
            _, qw, qx, qy, qz, tx, ty, tz, cam_id = struct.unpack('<I7dI', f.read(64))
            name = b''
            while (c := f.read(1)) != b'\0':
                name += c
            f.seek(24 * struct.unpack('<Q', f.read(8))[0], 1)
            images.append((name.decode(), cam_id, np.array([qw, qx, qy, qz]), np.array([tx, ty, tz])))
    return images

def intrinsics(cam):
    w, h, fx, fy, cx, cy = cam
    if abs(cx - w / 2) > 0.5 or abs(cy - h / 2) > 0.5:
        raise ValueError('principal point is not at the image centre, which cameras.project cannot represent')
    return [[fx, 0, 0], [0, fy, 0], [cx, cy, 1]]

def to_poses(cameras, images, car):
    s = np.cbrt(np.linalg.det(car[:3, :3]))
    Rm = car[:3, :3] / s
    if s <= 0 or not np.allclose(Rm @ Rm.T, np.eye(3), atol=1e-6) or not np.allclose(car[3], [0, 0, 0, 1]):
        raise ValueError('colmap_to_car must be a similarity with positive scale, no mirroring and bottom row 0 0 0 1')
    poses = {}
    for name, cam_id, qvec, tvec in images:
        R_c = quat_matrix(qvec)
        centre = (car @ np.append(-R_c.T @ tvec, 1))[:3]
        poses[name] = {
            'translation': centre.tolist(),
            'rotation_xyzw': quat_xyzw(Rm @ R_c.T @ FLIP).tolist(),
            'intrinsics_columns': intrinsics(cameras[cam_id]),
        }
    return poses

def main(sparse_dir, car_space_path, out_path):
    car_space = json.load(open(car_space_path))
    if car_space['units'] != 'm':
        raise ValueError(f"car space units are {car_space['units']!r}, expected 'm'")
    car = np.array(car_space['colmap_to_car'], float).reshape(4, 4)
    cameras = read_cameras(f'{sparse_dir}/cameras.bin')
    poses = to_poses(cameras, read_images(f'{sparse_dir}/images.bin'), car)
    json.dump(poses, open(out_path, 'w'), indent=1)
    print(f'{len(poses)} poses -> {out_path}')

if __name__ == '__main__':
    if len(sys.argv) != 4:
        sys.exit('usage: colmap_to_poses.py UNDISTORTED_SPARSE_DIR CAR_SPACE_JSON OUT_JSON')
    main(*sys.argv[1:])

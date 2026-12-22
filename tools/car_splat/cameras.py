# Where car-space points land in each video frame, from the poses colmap_to_poses.py writes.
import numpy as np

def rotation(pose):
    x, y, z, w = pose['rotation_xyzw']
    return np.array([[1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)], [2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)], [2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)]])

def project(points, pose, size):
    # Pixel position (at `size`, width by height) and depth of each point in this camera, and whether it's in front and in frame.
    K = np.array(pose['intrinsics_columns']).T
    c = (points - pose['translation']) @ rotation(pose) * [1, -1, -1]   # the camera looks down -Z with +Y up, as in ARKit; images have +Y down
    W, H = size
    front = c[:, 2] > 1e-6
    z = np.where(front, c[:, 2], 1)
    u = (K[0, 0] * c[:, 0] / z + K[0, 2]) * W / (2 * K[0, 2])
    v = (K[1, 1] * c[:, 1] / z + K[1, 2]) * H / (2 * K[1, 2])
    seen = front & (u >= 0) & (u < W) & (v >= 0) & (v < H)
    return u.astype(int), v.astype(int), z, seen

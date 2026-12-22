# Checks that colmap_to_poses.py reads COLMAP's binary files and that a point lands on the same pixel through a COLMAP camera and its converted car-space pose.
import os, struct, sys, tempfile, unittest
import numpy as np
TOOLS = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
sys.path[:0] = [os.path.join(TOOLS, 'car_splat'), os.path.join(TOOLS, 'car_scan')]
import cameras
import colmap_to_poses as cp

W, H = 640, 360
CAMERA = (W, H, 500., 510., W / 2, H / 2)

def unit(rng):
    q = rng.normal(size=4)
    return q / np.linalg.norm(q)

class Projection(unittest.TestCase):
    def test_point_lands_on_the_same_pixel_and_metric_depth(self):
        rng = np.random.default_rng(0)
        for _ in range(20):
            q, t, s = unit(rng), rng.normal(size=3), rng.uniform(0.5, 4)
            R = cp.quat_matrix(q)
            car = np.eye(4)
            car[:3, :3] = s * cp.quat_matrix(unit(rng))
            car[:3, 3] = rng.normal(size=3) * 3
            pose = cp.to_poses({1: CAMERA}, [('a.jpg', 1, q, t)], car)['a.jpg']
            seen_from_camera = np.c_[rng.uniform(-0.5, 0.5, (50, 2)), rng.uniform(2, 6, 50)]
            world = (seen_from_camera - t) @ R @ car[:3, :3].T + car[:3, 3]
            u, v, z, ok = cameras.project(world, pose, (W, H))
            self.assertTrue(ok.all())
            x, y, depth = seen_from_camera.T
            np.testing.assert_array_equal(u, np.floor(x * 500 / depth + W / 2).astype(int))
            np.testing.assert_array_equal(v, np.floor(y * 510 / depth + H / 2).astype(int))
            np.testing.assert_allclose(z, s * depth, rtol=1e-9)

class BinaryFiles(unittest.TestCase):
    def write(self, data):
        f = tempfile.NamedTemporaryFile(delete=False)
        self.addCleanup(os.unlink, f.name)
        with f: f.write(data)
        return f.name

    def test_reads_a_pinhole_camera(self):
        path = self.write(struct.pack('<QIiQQ4d', 1, 7, 1, W, H, *CAMERA[2:]))
        self.assertEqual(cp.read_cameras(path), {7: CAMERA})

    def test_refuses_a_distorted_camera(self):
        path = self.write(struct.pack('<QIiQQ8d', 1, 1, 4, W, H, *[1.0] * 8))
        with self.assertRaises(ValueError):
            cp.read_cameras(path)

    def test_reads_images_past_their_feature_points(self):
        def image(i, name, points):
            return struct.pack('<I7dI', i, 1, 0, 0, 0, i, 2, 3, 7) + name + b'\0' + struct.pack('<Q', points) + bytes(24 * points)
        images = cp.read_images(self.write(struct.pack('<Q', 2) + image(1, b'a.jpg', 3) + image(2, b'b.jpg', 0)))
        self.assertEqual([(name, cam) for name, cam, _, _ in images], [('a.jpg', 7), ('b.jpg', 7)])
        np.testing.assert_allclose(images[1][3], [2, 2, 3])

    def test_refuses_an_off_centre_principal_point(self):
        with self.assertRaises(ValueError):
            cp.intrinsics((W, H, 500., 500., W / 2 + 5, H / 2))

if __name__ == '__main__':
    unittest.main()

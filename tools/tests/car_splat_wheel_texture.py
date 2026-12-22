# Checks how wheel_texture.py finds the spoke count, makes a wheel rotationally symmetric and rejects hubs the camera cannot see, on synthetic input.
import os, sys, unittest
import numpy as np
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'car_splat'))
import wheel_texture as wt

def spoke_lum(n):
    _, _, _, ang = wt.polar()
    return 128 + 60 * np.cos(n * np.radians(ang))

class SpokeCount(unittest.TestCase):
    def test_finds_every_spoke_count(self):
        for n in range(3, 13):
            with self.subTest(n=n):
                found, _ = wt.spoke_count(spoke_lum(n))
                self.assertEqual(found, n)

    def test_noise_has_no_spokes(self):
        noise = np.random.default_rng(0).uniform(0, 255, (128, 128))
        with self.assertRaises(ValueError):
            wt.spoke_count(noise)

class Symmetrise(unittest.TestCase):
    def test_output_is_rotationally_symmetric(self):
        y, x = np.mgrid[0:128, 0:128] / 128.0 * 2 * np.pi
        lin = np.dstack([0.5 + 0.5 * np.sin(3 * x) * np.cos(5 * y)] * 3)
        out = wt.symmetrise(lin, 0.0, 8)
        self.assertLess(wt.symmetry_error(out * 255, 8), 1.0)
        self.assertGreater(wt.symmetry_error(lin * 255, 8), 1.0)

class Arguments(unittest.TestCase):
    def test_hub_needs_exactly_three_numbers(self):
        np.testing.assert_allclose(wt.parse_hub('-0.8,1.3,0.3'), [-0.8, 1.3, 0.3])
        with self.assertRaises(ValueError):
            wt.parse_hub('-0.8,1.3')

    def test_frame_must_exist_and_see_the_hub_side(self):
        poses = {'left.png': {'translation': [-4, 0, 1]}, 'right.png': {'translation': [4, 0, 1]}}
        hub = np.array([-0.8, 1.3, 0.3])
        self.assertEqual(wt.frame_pose(poses, 'left.png', hub), poses['left.png'])
        for name in ('missing.png', 'right.png'):
            with self.subTest(name), self.assertRaises(ValueError):
                wt.frame_pose(poses, name, hub)

class Rectify(unittest.TestCase):
    def test_wheel_out_of_view_raises(self):
        img = np.zeros((128, 128, 3), np.uint8)
        pose = {'translation': [0, 0, 0], 'rotation_xyzw': [0, 0, 0, 1],
                'intrinsics_columns': [[100, 0, 0], [0, 100, 0], [64, 64, 1]]}
        hub = np.array([-1.0, 0.0, 2.0])
        with self.assertRaises(ValueError):
            wt.rectify(img, pose, hub, 0.3, -1.0, 16)

def side_camera(x):
    return {'translation': [-3, 0, 0], 'rotation_xyzw': [0.5, -0.5, -0.5, 0.5],
            'intrinsics_columns': [[x, 0, 0], [0, x, 0], [64, 64, 1]]}

class TextureScan(unittest.TestCase):
    def test_colour_is_not_darkened_where_the_frame_edge_cuts_the_wheel(self):
        img = np.full((128, 128, 3), 200.0)
        scan, seen = wt.texture_scan(img, side_camera(800), np.array([-0.8, 0.0, 0.0]), 0.3, -1.0, 1.0)
        self.assertTrue(((seen > 0) & (seen < 1)).any())
        np.testing.assert_allclose(scan[seen > 0], 200)

class RimFit(unittest.TestCase):
    def test_too_little_visible_rim_is_an_error(self):
        ok = np.zeros((128, 128), bool)
        with self.assertRaises(ValueError):
            wt.fit_rim(np.random.default_rng(0).uniform(0, 255, (128, 128)), ok)

if __name__ == '__main__':
    unittest.main()

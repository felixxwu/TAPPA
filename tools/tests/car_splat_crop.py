# Checks how crop_splat.py moves and keeps splats, and how car_space.py finds the axles, the up rotation and the length, on synthetic input.
import os, sys, unittest
from unittest import mock
import numpy as np
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'car_splat'))
import crop_splat as cr
import car_space
from colmap_to_poses import quat_matrix


def random_rotation(rng):
    q = rng.normal(size=4)
    return quat_matrix(q / np.linalg.norm(q))


class SimilarityTransform(unittest.TestCase):
    def setUp(self):
        self.rng = np.random.default_rng(3)
        self.R = random_rotation(self.rng)
        self.s = 0.7383

    def test_quaternion_round_trips_and_composes_with_rotation(self):
        q = self.rng.normal(size=4)
        q /= np.linalg.norm(q)
        np.testing.assert_allclose(quat_matrix(cr.quat_from_matrix(self.R)), self.R, atol=1e-9)
        got = cr.quat_mul(cr.quat_from_matrix(self.R), q)
        np.testing.assert_allclose(quat_matrix(got), self.R @ quat_matrix(q), atol=1e-9)

    def test_covariance_scales_and_rotates(self):
        q = self.rng.normal(size=4)
        q /= np.linalg.norm(q)
        log_scale = self.rng.normal(size=3) * 0.3
        cov = quat_matrix(q) @ np.diag(np.exp(2 * log_scale)) @ quat_matrix(q).T
        q2 = cr.quat_mul(cr.quat_from_matrix(self.R), q)
        log_scale2 = log_scale + np.log(self.s)
        cov2 = quat_matrix(q2) @ np.diag(np.exp(2 * log_scale2)) @ quat_matrix(q2).T
        np.testing.assert_allclose(cov2, self.s ** 2 * self.R @ cov @ self.R.T, atol=1e-9)

    def test_degree_one_sh_follows_the_rotation(self):
        dirs = self.rng.normal(size=(50, 3))
        dirs /= np.linalg.norm(dirs, axis=1, keepdims=True)
        D = cr.sh_rotation(self.R, 1, dirs)
        coef = self.rng.normal(size=(3, 3))
        w = self.rng.normal(size=(20, 3))
        w /= np.linalg.norm(w, axis=1, keepdims=True)
        np.testing.assert_allclose((coef @ D.T) @ cr.sh_band(w, 1).T,
                                   coef @ cr.sh_band(w @ self.R, 1).T, atol=1e-9)


    def test_colour_follows_the_rotation_when_the_file_lists_properties_alphabetically(self):
        for bands in (1, 2, 3):
            per = (bands + 1) ** 2 - 1
            props = sorted(f'f_rest_{i}' for i in range(3 * per))
            coef = self.rng.normal(size=(4, 3 * per))
            data = np.empty_like(coef)
            for i in range(3 * per):
                data[:, props.index(f'f_rest_{i}')] = coef[:, i]
            turned = cr.rotate_rest(data[:, cr.rest_columns(props)], self.R)
            w = self.rng.normal(size=(20, 3))
            w /= np.linalg.norm(w, axis=1, keepdims=True)

            def colour(c, dirs):
                basis = np.concatenate([cr.sh_band(dirs, l) for l in range(1, bands + 1)], 1)
                return c.reshape(4, 3, per) @ basis.T
            np.testing.assert_allclose(colour(turned, w), colour(coef, w @ self.R), atol=1e-9)


class HubsFromCar(unittest.TestCase):
    def test_a_corner_with_no_low_splats_is_an_error(self):
        low = np.array([[0.7, 1.3, 0.1], [-0.7, 1.3, 0.1], [0.7, -1.3, 0.1]])
        with self.assertRaises(ValueError):
            cr.hubs_from_car(low)
        self.assertEqual(len(cr.hubs_from_car(np.vstack([low, [-0.7, -1.3, 0.1]]))), 4)


class KeepMask(unittest.TestCase):
    def test_keeps_inside_splats_and_ground_near_a_tyre_only(self):
        xyz = np.array([
            [0.0, 0.0, 0.5],
            [3.0, 0.0, 0.5],
            [0.0, 0.0, -0.5],
            [0.8, 0.8, 0.0],
            [-3.0, -3.0, 0.0],
            [0.0, 0.0, 0.5],
        ])
        op = np.array([0.5, 0.5, 0.5, 0.5, 0.5, 0.01])
        box = (np.array([-1.0, -1.0, 0.02]), np.array([1.0, 1.0, 1.5]))
        keep = cr.keep_mask(xyz, op, box, [(0.8, 0.8)], 0.35, 0.05)
        np.testing.assert_array_equal(keep, [True, False, False, True, False, False])


class Arguments(unittest.TestCase):
    def test_refuses_to_write_over_the_input_splat(self):
        argv = ['crop_splat.py', 'scan.ply', 'car_space.json', '-o', './scan.ply']
        with mock.patch.object(sys, 'argv', argv), self.assertRaises(SystemExit):
            cr.main()

class AxleFinder(unittest.TestCase):
    def test_finds_both_axles_among_noise(self):
        rng = np.random.default_rng(5)
        s = 0.5
        front_y, rear_y = 1.3, -1.3
        wheels = [(x, y) for x in (-0.8, 0.8) for y in (front_y, rear_y)]
        parts = []
        for x, y in wheels:
            parts.append(np.column_stack([
                x + rng.normal(0, 0.01, 300), y + rng.normal(0, 0.01, 300), rng.uniform(0.2, 0.35, 300)]))
        parts.append(np.column_stack([rng.uniform(-0.85, 0.85, 1000), rng.uniform(-1.9, 1.9, 1000), rng.uniform(0.05, 0.6, 1000)]))
        parts.append(np.column_stack([rng.uniform(-0.85, 0.85, 2000), rng.uniform(-1.9, 1.9, 2000), rng.uniform(0.6, 1.4, 2000)]))
        pts = np.vstack(parts)
        Xp, Yp, Zp = pts[:, 0] / s, pts[:, 1] / s, pts[:, 2] / s
        rear, front = car_space.find_axles(Yp, Xp, Zp, s)
        self.assertLess(abs(rear * s - rear_y), 0.03)
        self.assertLess(abs(front * s - front_y), 0.03)

    def test_centres_on_round_wheels(self):
        for seed in range(5):
            rng = np.random.default_rng(seed)
            parts = [np.column_stack([rng.choice([-0.8, 0.8], 20000), rng.uniform(-2.15, 2.15, 20000), rng.uniform(0.3, 1.4, 20000)])]
            for x in (-0.8, 0.8):
                for y in (-1.25, 1.25):
                    r, a = 0.3 * np.sqrt(rng.random(2000)), rng.uniform(0, 2 * np.pi, 2000)
                    parts.append(np.column_stack([x + rng.normal(0, 0.01, 2000), y + r * np.cos(a), 0.3 + r * np.sin(a)]))
            X, Y, Z = np.vstack(parts).T
            rear, front = car_space.find_axles(Y, X, Z, 1.0)
            self.assertLess(abs(rear + 1.25), 0.03)
            self.assertLess(abs(front - 1.25), 0.03)


class UpRotation(unittest.TestCase):
    def test_is_a_proper_rotation_even_when_upside_down(self):
        z = np.array([0.0, 0.0, 1.0])
        for a in (z, -z, np.array([1e-9, 0, -1.0]), np.array([0.3, -0.2, 0.9])):
            R = car_space.rot_from_to(a, z)
            np.testing.assert_allclose(R @ a / np.linalg.norm(a), z, atol=1e-6)
            self.assertAlmostEqual(np.linalg.det(R), 1)


if __name__ == '__main__':
    unittest.main()

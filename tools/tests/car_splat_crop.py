# Checks how crop_splat.py moves and keeps splats, and how car_space.py finds the axles, the up rotation and the whole fit, on synthetic input.
import contextlib, io, json, os, struct, sys, tempfile, unittest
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


class Crop(unittest.TestCase):
    def test_keeps_the_ground_under_a_wheel_that_stands_apart_from_a_sparse_body(self):
        rng = np.random.default_rng(7)
        body = rng.uniform([-0.7, -2, 0.4], [0.7, 2, 1.4], (40000, 3))
        wheels = [rng.uniform([x, y - 0.3, 0.1], [x + 0.1, y + 0.3, 0.6], (2000, 3))
                  for x, y in ((-0.8, 1.3), (0.7, 1.3), (-0.8, -1.3), (0.79, -1.3))]
        ground = np.array([[0.85, -1.3, 0.0], [0.0, 0.0, 0.0]])
        xyz = np.vstack([body, *wheels, ground])
        props = ['x', 'y', 'z', 'opacity', 'rot_0', 'rot_1', 'rot_2', 'rot_3', 'scale_0', 'scale_1', 'scale_2']
        rest = np.tile([4.0, 1, 0, 0, 0, -5, -5, -5], (len(xyz), 1))
        header = 'ply\nformat binary_little_endian 1.0\nelement vertex 0\n' + ''.join(
            f'property float {p}\n' for p in props) + 'end_header\n'

        with tempfile.TemporaryDirectory() as work:
            splat, space, out = (os.path.join(work, n) for n in ('scan.ply', 'car_space.json', 'cropped.ply'))
            car_space.write_ply(splat, header.encode(), np.column_stack([xyz, rest]))
            with open(space, 'w') as f:
                json.dump({'colmap_to_car': np.eye(4).reshape(-1).tolist()}, f)
            with mock.patch.object(sys, 'argv', ['crop_splat.py', splat, space, '-o', out]), contextlib.redirect_stdout(io.StringIO()):
                cr.main()
            kept = car_space.read_ply(out)[2][:, :3]

        np.testing.assert_allclose(kept[kept[:, 2] < 0.05], ground[:1], atol=1e-6)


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


class CarSpaceFit(unittest.TestCase):
    LENGTH = 4.4

    def lopsided_car(self, rng):
        # A tapered car whose front right and rear left were scanned more densely than the other two corners.
        def shell(n):
            sides, y, z = rng.choice([-1, 1], n), rng.uniform(-2.2, 2.2, n), rng.uniform(0.3, 0.9, n)
            return np.column_stack([sides * (0.9 - 0.04 * y ** 2), y, z])
        body = shell(12000)
        extra = shell(4000)
        roof = np.column_stack([rng.uniform(-0.6, 0.6, 6000), rng.uniform(-1.4, 0.8, 6000), rng.uniform(1.35, 1.4, 6000)])
        pillars = np.column_stack([rng.choice([-0.65, 0.65], 6000), rng.uniform(-1.4, 0.8, 6000), rng.uniform(0.9, 1.4, 6000)])
        wheels = []
        for x in (-0.82, 0.82):
            for y in (-1.3, 1.3):
                r, a = 0.3 * np.sqrt(rng.random(3000)), rng.uniform(0, 2 * np.pi, 3000)
                wheels.append(np.column_stack([x + rng.normal(0, 0.01, 3000), y + r * np.cos(a), 0.3 + r * np.sin(a)]))
        return np.vstack([body, extra[extra[:, 0] * extra[:, 1] > 0], roof, pillars, *wheels])

    def test_puts_a_lopsided_scan_straight_and_to_scale(self):
        rng = np.random.default_rng(11)
        car = self.lopsided_car(rng)
        floor = np.column_stack([rng.uniform(-6, 6, (60000, 2)), rng.normal(0, 0.003, 60000)])
        R, scale, shift = random_rotation(rng), 0.7, np.array([1.0, -2.0, 0.5])
        to_colmap = lambda p: (p @ R.T) / scale + shift
        points = to_colmap(np.vstack([car, floor]))

        with tempfile.TemporaryDirectory() as work:
            splat, out = os.path.join(work, 'scan.ply'), os.path.join(work, 'car_space.json')
            header = 'ply\nformat binary_little_endian 1.0\nelement vertex 0\n' + ''.join(
                f'property float {p}\n' for p in ('x', 'y', 'z', 'opacity')) + 'end_header\n'
            car_space.write_ply(splat, header.encode(), np.column_stack([points, np.full(len(points), 4.0)]))
            with open(os.path.join(work, 'images.bin'), 'wb') as f:
                f.write(struct.pack('<Q', 24))
                for i in range(24):
                    a = 2 * np.pi * i / 24
                    centre = to_colmap(np.array([5 * np.sin(a), 5 * np.cos(a), 1.5]))
                    f.write(struct.pack('<I7dI', i, 1, 0, 0, 0, *-centre, 1) + f'{i:05}.jpg'.encode() + b'\0' + struct.pack('<Q', 0))
            argv = ['car_space.py', splat, work, '--length', str(self.LENGTH), '--front-frame', '00000', '-o', out]
            with mock.patch.object(sys, 'argv', argv), contextlib.redirect_stdout(io.StringIO()):
                car_space.main()
            with open(out) as f:
                M = np.array(json.load(f)['colmap_to_car']).reshape(4, 4)

        corners = np.array([[x, y, z] for x in (-0.9, 0.9) for y in (-2.2, 2.2) for z in (0.0, 1.4)])
        np.testing.assert_allclose(to_colmap(corners) @ M[:3, :3].T + M[:3, 3], corners, atol=0.03)


class FitGround(unittest.TestCase):
    def test_a_sparse_tilted_floor_under_a_denser_car_is_the_ground(self):
        rng = np.random.default_rng(1)
        angle = np.linspace(0, 2 * np.pi, 100, endpoint=False)
        cameras = np.c_[3 * np.cos(angle), 3 * np.sin(angle), rng.normal(1.4, 0.02, 100)]
        floor = np.c_[rng.uniform(-2.5, 2.5, (1500, 2)), rng.normal(0, 0.005, 1500)]
        floor[:, 2] += 0.03 * floor[:, 0]
        car = np.c_[rng.uniform(-1, 1, 15000), rng.uniform(-2, 2, 15000), rng.normal(0.7, 0.15, 15000)]
        xyz = np.r_[floor, car]
        rot, ground, _, _ = car_space.fit_ground(cameras, xyz, np.ones(len(xyz)), 3.0)
        heights = (floor - ground) @ rot[2]
        self.assertLess(np.abs(heights).max(), 0.05)
        self.assertGreater(rot[2] @ [0, 0, 1], 0)


if __name__ == '__main__':
    unittest.main()

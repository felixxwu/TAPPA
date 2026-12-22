# Checks how texture_frames.py picks each body point's colour from posed frames: median, visibility and masks, on synthetic cameras.
import contextlib, io, os, sys, tempfile, types, importlib.util, unittest, unittest.mock
import numpy as np
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'car_splat'))
if importlib.util.find_spec('bpy') is None:
    for name in ('bpy', 'mathutils'): sys.modules.setdefault(name, types.ModuleType(name))
    sys.modules['mathutils'].Vector = lambda v: np.asarray(v)
import texture_frames as tf
import texturing

W, H = tf.W, tf.H

def camera_above():
    return {'translation': [0.0, 0.0, 5.0], 'rotation_xyzw': [0.0, 0.0, 0.0, 1.0],
            'intrinsics_columns': [[640.0, 0, 0], [0, 640.0, 0], [320.0, 180.0, 1]]}

def plane(half, z, n):
    xs = np.linspace(-half, half, n)
    return np.array([(x, y, z) for x in xs for y in xs], np.float32)

def frame(colour, keep=None):
    rgb = np.full((H, W, 3), colour, np.uint8)
    return camera_above(), rgb, np.ones((H, W), bool) if keep is None else keep

def sample(points, frames, surface, combine='median'):
    normals = np.tile([0.0, 0.0, 1.0], (len(points), 1)).astype(np.float32)
    return tf.sample_frames(points, normals, surface, frames, combine)

class SampleFrames(unittest.TestCase):
    def setUp(self):
        self.body = plane(0.2, 0.0, 41)

    def test_median_ignores_a_highlight_that_the_mean_keeps(self):
        frames = [frame(100)] * 5 + [frame(255)]
        median, _ = sample(self.body, frames, self.body, 'median')
        mean, _ = sample(self.body, frames, self.body, 'mean')
        self.assertTrue(np.allclose(median, 100 / 255, atol=1 / 255))
        self.assertGreater(mean.mean(), 110 / 255)

    def test_point_behind_another_surface_takes_no_colour(self):
        occluder = np.array([(x, y, 2.0) for x in np.linspace(-0.05, 0.05, 201) for y in np.linspace(-0.25, 0.25, 201)], np.float32)
        frames = [frame(100)]
        colour, total = sample(self.body, frames, np.vstack([self.body, occluder]))
        x = self.body[:, 0]
        hidden = np.abs(x) <= 0.03
        outside = np.abs(x) >= 0.15
        self.assertTrue((total[hidden] == 0).all())
        self.assertTrue((total[outside] > 0).all())
        self.assertTrue(np.allclose(colour[outside], 100 / 255, atol=1 / 255))

    def test_a_large_triangle_hides_what_is_behind_it(self):
        big = FakeMesh(np.array([(-2, -2, 2), (2, -2, 2), (0, 2, 2)], np.float32), np.array([[0, 1, 2]]))
        _, total = sample(self.body, [frame(100)], tf.dense_surface(big))
        self.assertTrue((total == 0).all())

    def test_a_surface_seen_at_a_shallow_angle_does_not_hide_itself(self):
        slope = np.array([(-1, -0.2, -4), (1, -0.2, -4), (1, 0.2, 0), (-1, 0.2, 0)], np.float32)
        surface = tf.dense_surface(FakeMesh(slope, np.array([[0, 1, 2], [0, 2, 3]])))
        points = np.array([(0, y, 10 * y - 2) for y in np.linspace(-0.1, 0.1, 21)])
        normals = np.tile([0, -10.0, 1.0], (len(points), 1))
        _, total = tf.sample_frames(points, normals, surface, [frame(100)])
        self.assertTrue((total > 0).all())

    def test_chunks_give_the_same_answer(self):
        normals = np.tile([0.0, 0.0, 1.0], (len(self.body), 1))
        rgb = np.random.default_rng(0).integers(0, 255, (H, W, 3), np.uint8)
        frames = [(camera_above(), rgb, np.ones((H, W), bool))]
        whole = tf.sample_frames(self.body, normals, self.body, frames)
        parts = tf.sample_frames(self.body, normals, self.body, frames, chunk=100)
        np.testing.assert_array_equal(whole[0], parts[0])
        np.testing.assert_array_equal(whole[1], parts[1])

    def test_masked_pixels_are_not_used(self):
        keep = np.ones((H, W), bool)
        keep[:, 300:341] = False
        rgb = np.full((H, W, 3), 100, np.uint8)
        rgb[:, 300:341] = (255, 0, 0)
        frames = [(camera_above(), rgb, keep)]
        colour, total = sample(self.body, frames, self.body)
        x = self.body[:, 0]
        self.assertTrue((total[np.abs(x) <= 0.1] == 0).all())
        seen = np.abs(x) >= 0.19
        self.assertTrue((total[seen] > 0).all())
        self.assertTrue(np.allclose(colour[seen], 100 / 255, atol=1 / 255))

class TopPanels(unittest.TestCase):
    def test_faces_split_at_a_crease_and_sides_are_left_out(self):
        faces = np.array([[0, 1, 2], [1, 2, 3], [2, 3, 4], [3, 4, 5]])
        tilt = lambda deg: [np.sin(np.radians(deg)), 0, np.cos(np.radians(deg))]
        group = tf.top_panels(faces, np.array([tilt(0), tilt(5), tilt(35), tilt(90)]))
        self.assertEqual(group[0], group[1])
        self.assertNotEqual(group[1], group[2])
        self.assertEqual(group[3], -1)

    def top(self, frames, **kw):
        body = plane(0.2, 0.0, 41)
        one = np.zeros(len(body), int)
        return body, *tf.sample_panels(body, np.tile([0.0, 0.0, 1.0], (len(body), 1)), one, one, body, frames, **kw)

    def test_glass_comes_from_its_least_washed_out_frame(self):
        def shot(grey, x):
            pose, rgb, keep = frame(grey)
            return {**pose, 'translation': [x, 0.0, 5.0]}, rgb, keep
        _, colour, total, choice, painted = self.top([shot(200, -1), shot(60, 0), shot(200, 1)])
        self.assertTrue(np.allclose(colour, 60 / 255, atol=1 / 255))
        self.assertTrue((choice == 1).all() and (total == 1).all() and not painted.any())

    def test_glass_averages_only_frames_shot_from_nearby(self):
        def shot(grey, x):
            pose, rgb, keep = frame(grey)
            return {**pose, 'translation': [x, 0.0, 5.0]}, rgb, keep
        _, colour, _, _, _ = self.top([shot(60, 0), shot(70, 0.1), shot(80, -0.1), shot(200, 1), shot(200, 1.1)], spread=0.2)
        self.assertTrue(np.allclose(colour, 70 / 255, atol=1 / 255))

    def test_paint_takes_the_median_of_every_frame(self):
        reds = [frame((red, 20, 40)) for red in (150, 170, 190, 200, 210)]
        _, colour, _, _, painted = self.top(reds)
        self.assertTrue(painted.all())
        self.assertTrue(np.allclose(colour[:, 0], 190 / 255, atol=1 / 255))

    def test_paint_leaves_out_frames_that_see_only_part_of_a_face(self):
        half = np.ones((H, W), bool); half[:, :320] = False
        whole = frame((190, 20, 40))
        _, colour, _, _, _ = self.top([whole] + [frame((150, 20, 40), half)] * 3)
        self.assertTrue(np.allclose(colour[:, 0], 190 / 255, atol=1 / 255))

    def test_what_the_best_frame_missed_comes_from_the_next(self):
        keep = np.ones((H, W), bool); keep[:, :310] = False
        body, _, _, choice, _ = self.top([frame((150, 20, 40), keep), frame((240, 150, 170))])
        self.assertTrue((choice[body[:, 0] < -0.1] == 1).all())
        self.assertTrue((choice[body[:, 0] > 0] == 0).all())

class GlassFaces(unittest.TestCase):
    def test_only_the_glass_material_is_glass(self):
        glass = tf.glass_faces(np.ones(3, bool), np.array([0, 1, 2]), ['Body', 'Glass_Windscreen', 'Paint_Bonnet'])
        self.assertEqual(glass.tolist(), [False, True, False])

class ParseSkip(unittest.TestCase):
    def test_no_skip_ranges_reads_no_frame_numbers(self):
        self.assertFalse(tf.in_ranges('frame_a.png', []))

    def test_skipping_needs_numbered_frame_names(self):
        with self.assertRaises(SystemExit):
            tf.in_ranges('frame_a.png', ['660'])

    def test_single_number_skips_that_frame(self):
        self.assertEqual(tf.parse_skip('660'), (660, 660))

    def test_bad_ranges_are_errors(self):
        for text in ('720-660', '660-', '-5', 'a-b'):
            with self.subTest(text), self.assertRaises(SystemExit):
                tf.parse_skip(text)

    def test_range_is_inclusive(self):
        self.assertEqual(tf.parse_skip('660-720'), (660, 720))

    def test_in_ranges_uses_the_parsed_ranges(self):
        self.assertTrue(tf.in_ranges('660.png', ['660']))
        self.assertFalse(tf.in_ranges('661.png', ['660']))
        self.assertTrue(tf.in_ranges('700.png', ['660-720']))
        self.assertFalse(tf.in_ranges('721.png', ['660-720']))

class Buffer:
    def __init__(self, values, count):
        self.values, self.count = np.asarray(values).ravel(), count
    def __len__(self): return self.count
    def foreach_get(self, _attribute, out): out[:] = self.values

class FakeMesh:
    def __init__(self, co, tris):
        self.vertices = Buffer(co, len(co))
        self.loop_triangles = Buffer(tris, len(tris))
    def calc_loop_triangles(self): pass

class SurfaceSamples(unittest.TestCase):
    def test_samples_lie_on_the_triangle(self):
        co = np.array([(0, 0, 0), (1, 0, 0), (0, 1, 0)], np.float32)
        pts = tf.dense_surface(FakeMesh(co, np.array([[0, 1, 2]])), spacing=0.1)
        self.assertTrue(np.allclose(pts[:, 2], 0))
        self.assertTrue((pts[:, 0] >= -1e-6).all() and (pts[:, 1] >= -1e-6).all() and (pts[:, 0] + pts[:, 1] <= 1 + 1e-6).all())
        for corner in co:
            self.assertTrue(np.isclose(pts, corner, atol=1e-6).all(1).any())

class CarSpacePoints(unittest.TestCase):
    def test_translation_moves_points(self):
        m = np.eye(4); m[:3, 3] = [1, 2, 3]
        out = tf.car_space_points(np.array([[0.0, 0, 0], [1, 1, 1]]), m)
        self.assertTrue(np.allclose(out, [[1, 2, 3], [2, 3, 4]]))

    def test_rotation_and_scale_apply_in_order(self):
        c, s = 0.0, 1.0
        rot_z = np.array([[c, -s, 0], [s, c, 0], [0, 0, 1.0]])
        m = np.eye(4); m[:3, :3] = rot_z * 2.0
        out = tf.car_space_points(np.array([[1.0, 0, 0], [0, 0, 1]]), m)
        self.assertTrue(np.allclose(out, [[0, 2, 0], [0, 0, 2]]))

class CoverageSplit(unittest.TestCase):
    def test_each_covered_texel_lands_in_exactly_one_bucket(self):
        covered = np.ones(6, bool)
        normal = np.tile([0.0, 0.0, 1.0], (6, 1)); normal[1, 2] = -1.0
        seen = np.array([1, 1, 0, 1, 0, 0], bool)
        mirrored = np.array([0, 0, 1, 1, 0, 0], bool)
        forced = np.array([0, 0, 0, 0, 1, 0], bool)
        split = texturing.coverage_split(covered, normal, seen, mirrored, forced)
        self.assertTrue((np.sum(list(split.values()), axis=0) == 1).all())
        self.assertEqual(split['seen by video'].tolist(), [1, 0, 0, 0, 0, 0])
        self.assertEqual(split['filled/grown'].tolist(), [0, 0, 0, 0, 0, 1])

class LoadFrames(unittest.TestCase):
    def load(self, on_disk, posed, skip=()):
        out = io.StringIO()
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(out), \
                unittest.mock.patch.object(tf, 'decode', lambda path, fmt, shape: np.zeros(shape, np.uint8)):
            for name in on_disk:
                open(os.path.join(folder, name), 'w').close()
            frames = tf.load_frames(dict.fromkeys(posed, {}), folder, None, skip, 0)
        return len(frames), out.getvalue()

    def test_posed_frames_missing_from_the_folder_are_reported_apart_from_skipped_ones(self):
        used, said = self.load(['1.jpg', '2.jpg'], ['1.jpg', '2.jpg', '3.jpg', '4.jpg', '5.jpg'], ['2'])
        self.assertEqual(used, 1)
        self.assertIn('1 skipped', said)
        self.assertRegex(said, r'WARNING: 3 of 5 posed frames are missing from .*3\.jpg')

    def test_a_missing_frame_that_is_skipped_anyway_is_no_warning(self):
        self.assertNotIn('WARNING', self.load(['1.jpg'], ['1.jpg', '2.jpg'], ['2'])[1])

class TyreSpace(unittest.TestCase):
    def test_flags_a_face_inside_a_tyre_and_ignores_one_outside(self):
        centroids = np.array([(-0.7, 1.25, 0.4), (0.0, 0.0, 1.0)])
        masks = tf.tyre_space_masks(centroids, 2.5, 1.4, 0.3, 0.2)
        self.assertEqual(list(masks['FL']), [True, False])
        self.assertFalse(masks['FR'].any())

if __name__ == '__main__':
    unittest.main()

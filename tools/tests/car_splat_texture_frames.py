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

class PaintRules(unittest.TestCase):
    def setUp(self):
        self.normal = np.array([[0, 0, 1], [0, 0, 1], [1, 0, 0], [1, 0, 0], [1, 0, 0], [0, 0, 1]], np.float32)
        self.covered = np.ones(6, bool)
        self.quality = np.array([1, 1, 5, 5, 5, 1], np.float32)
        self.col = np.tile(np.array([0.9, 0.9, 0.4, 0.4, 0.1, 0.9], np.float32)[:, None], (1, 3))
        self.slot = np.array([0, 0, 0, 0, 1, 2])
        self.names = ['Body', 'Glass_Windscreen', 'Paint_Bonnet']

    def test_paint_material_is_painted_and_glass_material_is_glass(self):
        paint, glass_mat, paint_rgb = tf.paint_rules(self.normal, self.covered, self.quality, self.col, self.slot,
            self.names, np.zeros(6, bool))
        self.assertEqual(list(paint), [False, False, False, False, False, True])
        self.assertEqual(list(glass_mat), [False, False, False, False, True, False])
        self.assertTrue(np.allclose(paint_rgb, 0.4))

    def test_falls_back_to_all_body_texels_when_none_face_sideways(self):
        up = np.tile([0.0, 0.0, 1.0], (6, 1)).astype(np.float32)
        paint, glass_mat, paint_rgb = tf.paint_rules(up, self.covered, self.quality, self.col, self.slot,
            self.names, np.zeros(6, bool))
        self.assertTrue(np.allclose(paint_rgb, 0.4))

    def test_unseen_texels_do_not_darken_the_paint(self):
        quality = np.array([0, 0, 5, 0, 0, 0], np.float32)
        col = np.where(quality[:, None] > 0, self.col, 0)
        _, _, paint_rgb = tf.paint_rules(self.normal, self.covered, quality, col, np.zeros(6, int), ['Body'], np.zeros(6, bool))
        self.assertTrue(np.allclose(paint_rgb, 0.4))

    def test_errors_when_no_body_texels_are_left(self):
        with self.assertRaises(SystemExit):
            tf.paint_rules(self.normal, np.zeros(6, bool), self.quality, self.col, self.slot, self.names, np.zeros(6, bool))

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
        pts = texturing.surface_points(FakeMesh(co, np.array([[0, 1, 2]])))
        self.assertEqual(len(pts), 3 + 7)
        self.assertTrue(np.allclose(pts[:, 2], 0))
        self.assertTrue((pts[:, 0] >= -1e-6).all() and (pts[:, 1] >= -1e-6).all() and (pts[:, 0] + pts[:, 1] <= 1 + 1e-6).all())
        self.assertTrue(np.allclose(pts[3], (1 / 3, 1 / 3, 0), atol=1e-6))
        self.assertTrue(np.allclose(pts[4], (0.5, 0, 0), atol=1e-6))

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

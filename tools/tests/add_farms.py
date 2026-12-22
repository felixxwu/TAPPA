# Checks that re-running tools/geo/add_farms.py removes only its own farm roads, on a synthetic level: `python3 tools/tests/add_farms.py`.
import base64, contextlib, io, json, os, runpy, subprocess, sys, tempfile, unittest
from unittest import mock
import numpy as np
from PIL import Image

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "geo", "add_farms.py")
SIZE = 400
LAYOUT = json.dumps({"style": "Round", "courtyard": [[-5, -5], [5, -5], [5, 5], [-5, 5]], "road": [[4, 0], [30, 0]], "slots": []})


def webp(pixels):
    buf = io.BytesIO()
    Image.fromarray(pixels).save(buf, "WEBP", lossless=True, exact=True)
    return base64.b64encode(buf.getvalue()).decode()


def road(width, *points):
    return [{"x": x, "z": z, "w": width, "m": None, "tension": 1} for x, z in points]


def yard(x, z):
    return [{"x": x + dx, "z": z + dz} for dx, dz in ((-10, -10), (10, -10), (10, 10), (-10, 10))]


def rerun(roads):
    """The level's roads after a run where the ground, all at sea level, is too low for any new farm."""
    height = np.zeros((SIZE + 1, SIZE + 1, 3), np.uint8)
    height[..., 0] = 128
    level = {
        "size": SIZE, "roads": roads, "buildings": [], "gravelYards": [yard(0, 0), yard(100, 0)],
        "farms": [{"id": 1, "roadChains": 1}, {"id": 2, "roadChains": 1}],
        "heightWebp": webp(height), "coverWebp": webp(np.zeros((SIZE, SIZE, 3), np.uint8)),
        "kinds": ["birch.glb"], "treesBin": base64.b64encode(bytes(7)).decode(),
    }
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, "level.json")
        with open(path, "w") as f:
            json.dump(level, f)
        with mock.patch.object(sys, "argv", [SCRIPT, path]), mock.patch.object(subprocess, "check_output", return_value=LAYOUT), contextlib.redirect_stdout(io.StringIO()):
            runpy.run_path(SCRIPT)
        with open(path) as f:
            return json.load(f)["roads"]


class Rerun(unittest.TestCase):
    def test_a_road_drawn_after_the_farms_is_kept(self):
        first, last = road(3.4, (-150, -90), (150, -90)), road(2.4, (-150, 90), (150, 90))
        farm_1, farm_2 = road(2.4, (0, 5), (0, 50), (0, 90)), road(2.4, (100, 5), (100, 90))
        self.assertEqual(rerun([first, farm_1, farm_2, last]), [first, last])

    def test_a_road_joined_to_a_farm_road_keeps_its_own_part(self):
        track, wide = road(2.4, (0, 5), (0, 50)), road(3.4, (0, 90), (80, 90), (150, 90))
        for joined, kept in ((track + wide, wide), ((track + wide)[::-1], wide[::-1])):
            other = road(3.4, (-150, -90), (150, -90))
            self.assertEqual(rerun([joined, other]), [kept, other])


if __name__ == "__main__":
    unittest.main()

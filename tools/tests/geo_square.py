# Checks that make_level.py, cover_mask.py and preview.py work on the same square, on synthetic ground: `python3 tools/tests/geo_square.py` (needs tools/geo/requirements.txt).
import base64, importlib.util, json, os, shutil, subprocess, sys, tempfile, unittest
import numpy as np
from PIL import Image

GEO = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "geo")
MISSING = [m for m in ("scipy", "pyproj") if importlib.util.find_spec(m) is None]
FETCHED = 300
CENTRE = (285500, 287500)
MOSAIC = (285000, 288000)
WOOD = (285560, 287540)


@unittest.skipIf(MISSING, f"needs {', '.join(MISSING)}: pip install -r tools/geo/requirements.txt")
class Square(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.geo = folder.name
        for script in ("make_level.py", "cover_mask.py", "preview.py"):
            shutil.copy(os.path.join(GEO, script), self.geo)
        self.data = os.path.join(self.geo, "data", "test")
        os.makedirs(self.data + "/lidar")
        ground = np.zeros((1000, 1000), np.float32)
        surface = ground.copy()
        row, col = MOSAIC[1] - WOOD[1], WOOD[0] - MOSAIC[0]
        surface[row - 15:row + 15, col - 15:col + 15] = 12
        np.save(self.data + "/lidar/dtm_mosaic.npy", ground)
        np.save(self.data + "/lidar/dsm_mosaic.npy", surface)
        from pyproj import Transformer
        lon_lat = Transformer.from_crs(27700, 4326, always_xy=True).transform
        (west, south), (east, north) = lon_lat(285000, 287000), lon_lat(286000, 288000)
        Image.new("RGB", (200, 200), (90, 120, 60)).save(self.data + "/satellite.jpg")
        ends = [lon_lat(285000, 287470), lon_lat(286000, 287470)]
        nodes = "".join(f'<node id="{i}" lon="{lon}" lat="{lat}"/>' for i, (lon, lat) in enumerate(ends))
        with open(self.data + "/osm.xml", "w") as f:
            f.write(f'<osm>{nodes}<way id="9"><nd ref="0"/><nd ref="1"/><tag k="highway" v="track"/></way></osm>')
        with open(self.data + "/meta.json", "w") as f:
            json.dump({"centre": CENTRE, "size": float(FETCHED), "mosaic_origin": MOSAIC, "sat_bbox": [west, south, east, north]}, f)

    def run_script(self, script, *args):
        done = subprocess.run([sys.executable, os.path.join(self.geo, script), "test", *map(str, args)], capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)

    def level(self):
        with open(self.data + "/level.json") as f:
            return json.load(f)

    def assert_cover_fits(self, size, centre):
        self.run_script("cover_mask.py")
        level = self.level()
        self.assertEqual(level["size"], size)
        cover = np.frombuffer(base64.b64decode(level["cover"]), np.uint8)
        self.assertEqual(len(cover), size * size)
        cover = cover.reshape(size, size)
        row, col = centre[1] + size // 2 - WOOD[1], WOOD[0] - centre[0] + size // 2
        self.assertFalse(cover[row - 10:row + 10, col - 10:col + 10].any(), "cover grows under the wood")
        self.assertTrue(cover[row + 22:row + 30, col - 10:col + 10].all(), "no cover beside the wood")

    def test_a_level_is_the_size_that_was_fetched(self):
        self.run_script("make_level.py")
        self.assert_cover_fits(FETCHED, CENTRE)

    def test_cover_follows_a_smaller_moved_square(self):
        centre = (CENTRE[0] + 40, CENTRE[1] + 10)
        self.run_script("make_level.py", "--size", 240, "--centre", *centre)
        self.assert_cover_fits(240, centre)

    def test_preview_draws_the_road(self):
        self.run_script("make_level.py")
        self.run_script("preview.py")
        picture = np.asarray(Image.open(self.data + "/level_preview.png"))
        road_row = round((CENTRE[1] - 287470 + FETCHED / 2) * 1000 / FETCHED)
        self.assertTrue((picture[road_row, 100:900] == 255).all())


if __name__ == "__main__":
    unittest.main()

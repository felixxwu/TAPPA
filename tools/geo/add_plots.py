"""Adds the starter farm's crop plots to a level save and clears the trees and cover inside them. Run: python3 tools/geo/add_plots.py <level.json>; re-bake afterwards."""
import base64, io, json, sys
import numpy as np
from PIL import Image

PLOTS = [
    {"farm": 2, "rows": 80, "pts": [(700, 1822), (730, 1824), (731, 1862), (698, 1860)]},
    {"farm": 2, "rows": 80, "pts": [(730, 1824), (760, 1826), (764, 1864), (731, 1862)]},
]
MARGIN = 2.0

path = sys.argv[1]
d = json.load(open(path))
half = d["size"] / 2


def inside(px, pz, poly):
    out = np.zeros(px.shape, bool)
    for a, b in zip(poly, poly[1:] + poly[:1]):
        out ^= ((a[1] > pz) != (b[1] > pz)) & (px < (b[0] - a[0]) * (pz - a[1]) / ((b[1] - a[1]) or 1e-9) + a[0])
    return out


def edge_dist(px, pz, poly):
    best = np.full(px.shape, 1e9)
    for a, b in zip(poly, poly[1:] + poly[:1]):
        abx, abz = b[0] - a[0], b[1] - a[1]
        t = np.clip(((px - a[0]) * abx + (pz - a[1]) * abz) / (abx * abx + abz * abz), 0, 1)
        best = np.minimum(best, np.hypot(px - a[0] - abx * t, pz - a[1] - abz * t))
    return best


def near(px, pz, poly):
    return inside(px, pz, poly) | (edge_dist(px, pz, poly) <= MARGIN)


trees = np.frombuffer(base64.b64decode(d["treesBin"]), np.uint8)
trees = trees[:len(trees) // 7 * 7].reshape(-1, 7).copy()
tx = (trees[:, 0].astype(int) | trees[:, 1].astype(int) << 8) / 10 - half
tz = (trees[:, 2].astype(int) | trees[:, 3].astype(int) << 8) / 10 - half
drop = np.zeros(len(trees), bool)
cover = np.array(Image.open(io.BytesIO(base64.b64decode(d["coverWebp"]))).convert("RGB"))[..., 0].copy()
cells = (np.arange(d["size"]) + 0.5 - half).astype(np.float32)
CX, CZ = np.meshgrid(cells, cells)
for p in PLOTS:
    drop |= near(tx, tz, p["pts"])
    cover[near(CX, CZ, p["pts"])] = 0
print("cleared", int(drop.sum()), "trees")
d["treesBin"] = base64.b64encode(trees[~drop].tobytes()).decode()
buf = io.BytesIO()
Image.fromarray(cover).save(buf, "WEBP", lossless=True, method=6, exact=True)
d["coverWebp"] = base64.b64encode(buf.getvalue()).decode()
d["plots"] = [{"farm": p["farm"], "rows": p["rows"], "pts": [{"x": x, "z": z} for x, z in p["pts"]]} for p in PLOTS]
json.dump(d, open(path, "w"), separators=(",", ":"), ensure_ascii=False)

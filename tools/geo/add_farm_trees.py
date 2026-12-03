"""Plants natural-looking tree stands round the starter farm (and bends the farm road once). Run: python3 tools/geo/add_farm_trees.py <level.json>; re-bake afterwards. Safe to re-run: it first cuts the tree list back to what the level had before."""
import base64, json, math, sys
import numpy as np

ORIGINAL_TREES = 183080
path = sys.argv[1]
d = json.load(open(path))
half = d["size"] / 2
rng = np.random.default_rng(11)

road = d["roads"][176]
if road[1]["x"] < 737:
    a, b, c = road[0], road[1], road[2]
    b["x"], b["z"] = round(a["x"] + c["x"] - b["x"], 1), round(a["z"] + c["z"] - b["z"], 1)


def curve(P):
    Q = [P[0]] + P + [P[-1]]
    out = []
    for a, b, c, e in zip(Q, Q[1:], Q[2:], Q[3:]):
        for j in range(21):
            t = j / 20
            out.append(tuple(0.5 * (2 * b[k] + (-a[k] + c[k]) * t + (2 * a[k] - 5 * b[k] + 4 * c[k] - e[k]) * t * t + (-a[k] + 3 * b[k] - 3 * c[k] + e[k]) * t ** 3) for k in (0, 1)))
    return out


road_pts = np.array([q for r in d["roads"] if any(abs(p["x"] - 740) < 250 and abs(p["z"] - 1900) < 250 for p in r) for q in (curve([(p["x"], p["z"]) for p in r]) if len(r) > 2 else [(p["x"], p["z"]) for p in r])])
farm = next(f for f in d["farms"] if f["id"] == 2)
parts = [(p["x"], p["z"]) for p in farm["parts"]]
boxes = [(min(q["x"] for q in p["pts"]) - 9, max(q["x"] for q in p["pts"]) + 9, min(q["z"] for q in p["pts"]) - 9, max(q["z"] for q in p["pts"]) + 9) for p in d["plots"]]


def free(x, z):
    if any(math.hypot(x - u, z - v) < 15 for u, v in parts):
        return False
    if np.hypot(road_pts[:, 0] - x, road_pts[:, 1] - z).min() < 8:
        return False
    return not any(x0 < x < x1 and z0 < z < z1 for x0, x1, z0, z1 in boxes)


# (centre x, z, radius m): irregular stands, not rectangles
STANDS = [(640, 1850, 55), (830, 1840, 50), (810, 1935, 40), (640, 1950, 46), (690, 1775, 32), (790, 1770, 30), (860, 1900, 28), (700, 2000, 36), (780, 2010, 30)]
SCALE = {3: (59, 106), 6: (46, 130), 7: (79, 178), 4: (84, 174), 5: (72, 140), 9: (58, 150)}
new = []
for cx, cz, R in STANDS:
    ph = rng.uniform(0, 6.28, 3)
    amp = rng.uniform(0.2, 0.4, 3)
    for _ in range(int(R * R * 0.4)):
        th, rr = rng.uniform(0, 6.2832), R * math.sqrt(rng.random()) * 1.3
        edge = R * (1 + amp[0] * math.sin(2 * th + ph[0]) + amp[1] * math.sin(3 * th + ph[1]) + amp[2] * math.sin(5 * th + ph[2]))
        depth = 1 - rr / edge
        if depth < 0 or rng.random() > 0.25 + 0.5 * depth:
            continue
        x, z = cx + rr * math.cos(th), cz + rr * math.sin(th)
        gap = 5 + 4 * (1 - depth) + rng.uniform(0, 3)
        if free(x, z) and all(math.hypot(x - u, z - v) > gap for u, v, _, _ in new):
            if depth > 0.45:
                k = int(rng.choice([3, 6], p=[0.75, 0.25]))
            else:
                k = int(rng.choice([7, 4, 5, 9, 3], p=[0.3, 0.2, 0.12, 0.2, 0.18]))
            lo, hi = SCALE[k]
            s = lo + (hi - lo) * (0.35 + 0.65 * min(1, depth * 2)) * rng.uniform(0.6, 1)
            new.append((x, z, k, int(s)))
for _ in range(60):
    x, z = rng.uniform(580, 890), rng.uniform(1730, 2060)
    if free(x, z) and all(math.hypot(x - u, z - v) > 9 for u, v, _, _ in new):
        k = int(rng.choice([7, 4, 5, 9]))
        new.append((x, z, k, int(rng.integers(*SCALE[k]))))
rows = np.zeros((len(new), 7), np.uint8)
for i, (x, z, k, s) in enumerate(new):
    px, pz = round((x + half) * 10), round((z + half) * 10)
    rows[i] = [px & 255, px >> 8, pz & 255, pz >> 8, rng.integers(256), s, k]
old = np.frombuffer(base64.b64decode(d["treesBin"]), np.uint8)
old = old[: ORIGINAL_TREES * 7]
d["treesBin"] = base64.b64encode(old.tobytes() + rows.tobytes()).decode()
print("planted", len(new))
json.dump(d, open(path, "w"), separators=(",", ":"), ensure_ascii=False)

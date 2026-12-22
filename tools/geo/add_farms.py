#!/usr/bin/env python3
"""Puts a seeded farmstead (crates/models farms.rs, via the farm_layout bin) on each site, and joins it to the road network.

Per site it adds a `farms` entry whose `parts` are the buildings (each with `dy`, its base's height above the farm origin's ground, since the bake merges them into one mesh), a `gravelYards`
polygon (the courtyard: gravel look, terrain left as it is) and a road chain from the farm's own track to the nearest
road node, then clears trees and ground cover off all of it. Safe to re-run: it first removes what an earlier run added
(buildings with a "farm" key, gravelYards, the farm-width road nodes leading out of a yard); cleared trees stay cleared.

Usage: python3 tools/geo/add_farms.py [tools/levels/hafren_5km.json]   then bake: cargo run -p models --release --bin bake_buildings <json>; cargo run -p bake --release -- <json>
"""
import base64, heapq, io, itertools, json, math, subprocess, sys
import numpy as np
from PIL import Image

SITES = [(-1981, 1627), (727, 1894), (-1729, 1036), (1141, -277), (-1702, -43), (-970, 1825), (-169, -820), (-58, 1237)]
ROAD_HALF = 2.4
ASTAR_CELL = 12.0
LOW = {"sitka_spruce": 5.4, "young_spruce": 3.0, "birch": 0.7, "rowan": 1.4, "alder": 1.3, "scrub": 0.7, "snow_laden_spruce": 4.0, "snowy_young_spruce": 2.3}
path = sys.argv[1] if len(sys.argv) > 1 else "tools/levels/hafren_5km.json"
d = json.load(open(path))
size, half = d["size"], d["size"] / 2


def seg_dist(px, pz, a, b):
    abx, abz = b[0] - a[0], b[1] - a[1]
    t = np.clip(((px - a[0]) * abx + (pz - a[1]) * abz) / (abx * abx + abz * abz or 1), 0, 1)
    return np.hypot(px - a[0] - abx * t, pz - a[1] - abz * t)


def poly_dist(px, pz, poly):
    """Distance to a convex-ish polygon, 0 inside."""
    inside = np.zeros(px.shape, bool)
    dist = np.full(px.shape, 1e9)
    for a, b in zip(poly, poly[1:] + poly[:1]):
        dist = np.minimum(dist, seg_dist(px, pz, a, b))
        inside ^= ((a[1] > pz) != (b[1] > pz)) & (px < (b[0] - a[0]) * (pz - a[1]) / ((b[1] - a[1]) or 1e-9) + a[0])
    return np.where(inside, 0.0, dist)


def without_farm_track(road, yards):
    """The road minus the farm-width nodes leading out of a yard, so a road joined on in the level editor is kept."""
    for _ in range(2):
        if any(poly_dist(np.float64(road[0]["x"]), np.float64(road[0]["z"]), yard) == 0 for yard in yards):
            road = list(itertools.dropwhile(lambda n: n["w"] == ROAD_HALF, road)) or road[:1]
        road = road[::-1]
    return road


# --- strip an earlier run (farm buildings now live in `farms[].parts`, one baked mesh and draw each)
old_yards = [[(p["x"], p["z"]) for p in yard] for yard in d.get("gravelYards", [])]
stripped = [(road, without_farm_track(road, old_yards)) for road in d["roads"]]
d["roads"] = [kept for road, kept in stripped if len(kept) > 1 or len(kept) == len(road)]
d["buildings"] = [b for b in d["buildings"] if "farm" not in b]
d.pop("gravelYards", None)
d.pop("farms", None)

# --- terrain
img = np.array(Image.open(io.BytesIO(base64.b64decode(d["heightWebp"]))).convert("RGB")).astype(np.int32)
H = ((img[..., 0] * 256 + img[..., 1]) - 32768) / 10.0
N = H.shape[0]
CELL = size / (N - 1)


def ground(x, z):
    gx, gz = (np.asarray(x) + half) / CELL, (np.asarray(z) + half) / CELL
    x0, z0 = np.clip(np.floor(gx).astype(int), 0, N - 2), np.clip(np.floor(gz).astype(int), 0, N - 2)
    fx, fz = gx - x0, gz - z0
    return (H[z0, x0] * (1 - fx) * (1 - fz) + H[z0, x0 + 1] * fx * (1 - fz) + H[z0 + 1, x0] * (1 - fx) * fz + H[z0 + 1, x0 + 1] * fx * fz)


# --- existing features
chains = [[(n["x"], n["z"]) for n in r] for r in d["roads"]]
nodes = np.array([p for c in chains for p in c])


def polyline_samples(cs, step=4.0):
    out = []
    for c in cs:
        for a, b in zip(c, c[1:]):
            k = max(1, int(math.dist(a, b) / step))
            out += [(a[0] + (b[0] - a[0]) * t / k, a[1] + (b[1] - a[1]) * t / k) for t in range(k + 1)]
    return np.array(out)


road_pts = polyline_samples(chains)
old_buildings = [(b["x"], b["z"], math.hypot(b["L"], b["W"]) / 2) for b in d["buildings"]]


def near_road(px, pz):
    """Distance from points to the nearest existing road sample."""
    pts = np.stack([np.atleast_1d(px), np.atleast_1d(pz)], 1)
    out = np.empty(len(pts))
    for i in range(0, len(pts), 256):
        chunk = pts[i:i + 256]
        out[i:i + 256] = np.sqrt(((chunk[:, None, :] - road_pts[None, :, :]) ** 2).sum(-1)).min(1)
    return out


# --- farm layouts
def layout(seed):
    return json.loads(subprocess.check_output(["cargo", "run", "-q", "-p", "models", "--release", "--bin", "farm_layout", str(seed)]))


def rot(x, z, phi):
    c, s = math.cos(phi), math.sin(phi)
    return x * c + z * s, -x * s + z * c


def corners(cx, cz, yaw, l, w):
    out = []
    for sx, sz in ((1, 1), (1, -1), (-1, 1), (-1, -1)):
        dx, dz = rot(sx * l / 2, sz * w / 2, yaw)
        out.append((cx + dx, cz + dz))
    return out


def place(site, lay, phi):
    """The layout moved to the site and turned by phi: courtyard, road, slots with world position and building rot."""
    sx, sz = site
    mv = lambda p: (sx + rot(p[0], p[1], phi)[0], sz + rot(p[0], p[1], phi)[1])
    slots = []
    for j, s in enumerate(lay["slots"]):
        x, z = mv((s["x"], s["z"]))
        slots.append({**s, "j": j, "wx": x, "wz": z, "wyaw": s["yaw"] + phi})
    return [mv(p) for p in lay["courtyard"]], [mv(p) for p in lay["road"]], slots


def check(court, slots, placed):
    """Returns the slots that can stay, or None when the layout can't be used here."""
    cx, cz = np.mean([p[0] for p in court]), np.mean([p[1] for p in court])
    ring = np.array(court)
    rh = ground(ring[:, 0], ring[:, 1])
    if rh.min() < 2.0 or np.ptp(rh) > 0.12 * max(np.ptp(ring[:, 0]), np.ptp(ring[:, 1])):
        return None
    if near_road(ring[:, 0], ring[:, 1]).min() < 8:
        return None
    keep = []
    for s in slots:
        cs = np.array(corners(s["wx"], s["wz"], s["wyaw"], s["l"], s["w"]))
        g = ground(cs[:, 0], cs[:, 1])
        gx = np.linspace(-s["l"] / 2, s["l"] / 2, max(2, int(s["l"] / 1.5)))
        gz = np.linspace(-s["w"] / 2, s["w"] / 2, max(2, int(s["w"] / 1.5)))
        px = s["wx"] + np.add.outer(gx * math.cos(s["wyaw"]), gz * math.sin(s["wyaw"]))
        pz = s["wz"] + np.add.outer(-gx * math.sin(s["wyaw"]), gz * math.cos(s["wyaw"]))
        dense = ground(px, pz)
        five = min(ground(s["wx"], s["wz"]), g.min())
        bad = dense.min() < 1.0 or five - dense.min() > 0.9 or np.ptp(dense) > 3.2 or near_road(cs[:, 0], cs[:, 1]).min() < 6
        bad = bad or any(math.hypot(s["wx"] - bx, s["wz"] - bz) < br + math.hypot(s["l"], s["w"]) / 2 + 3 for bx, bz, br in old_buildings)
        bad = bad or any(math.hypot(s["wx"] - ox, s["wz"] - oz) < 60 for ox, oz in placed)
        if bad:
            if s["kind"] in ("Farmhouse", "Barn"):
                return None
            continue
        keep.append({**s, "five": float(five)})
    return keep


# --- a road from the farm's track to the nearest road node, over gentle ground
gn = int(size / ASTAR_CELL)
gxs = (np.arange(gn) + 0.5) * ASTAR_CELL - half
GH = ground(gxs[None, :].repeat(gn, 0), gxs[:, None].repeat(gn, 1))
road_d = np.full((gn, gn), 1e9)
rs = road_pts[::2]
cell_of = lambda p: (int((p[1] + half) / ASTAR_CELL), int((p[0] + half) / ASTAR_CELL))
for x, z in rs:
    r, c = cell_of((x, z))
    for dr in range(-1, 2):
        for dc in range(-1, 2):
            if 0 <= r + dr < gn and 0 <= c + dc < gn:
                road_d[r + dr, c + dc] = 0


def astar(start, blocked):
    goal = np.zeros((gn, gn), bool)
    for x, z in nodes:
        r, c = cell_of((x, z))
        goal[max(0, r - 1):r + 2, max(0, c - 1):c + 2] = True
    s = cell_of(start)
    best = {s: 0.0}
    prev = {}
    heap = [(0.0, s)]
    while heap:
        cost, cur = heapq.heappop(heap)
        if cost > best.get(cur, 1e18):
            continue
        if goal[cur]:
            out = [cur]
            while out[-1] in prev:
                out.append(prev[out[-1]])
            return [(gxs[c], gxs[r]) for r, c in out[::-1]]
        for dr in (-1, 0, 1):
            for dc in (-1, 0, 1):
                nxt = (cur[0] + dr, cur[1] + dc)
                if (dr == 0 and dc == 0) or not (0 <= nxt[0] < gn and 0 <= nxt[1] < gn) or GH[nxt] < 1.0 or blocked[nxt]:
                    continue
                if road_d[nxt] == 0 and not goal[nxt]:
                    continue
                dist = ASTAR_CELL * math.hypot(dr, dc)
                slope = abs(GH[nxt] - GH[cur]) / dist
                step = cost + dist * (1 + (slope / 0.07) ** 2)
                if step < best.get(nxt, 1e18):
                    best[nxt], prev[nxt] = step, cur
                    heapq.heappush(heap, (step, nxt))
    return None


def simplify(pts, tol):
    if len(pts) < 3:
        return pts
    (ax, az), (bx, bz) = pts[0], pts[-1]
    L = math.hypot(bx - ax, bz - az) or 1
    dist = [abs((bx - ax) * (az - p[1]) - (ax - p[0]) * (bz - az)) / L for p in pts[1:-1]]
    k = int(np.argmax(dist))
    if dist[k] <= tol:
        return [pts[0], pts[-1]]
    return simplify(pts[:k + 2], tol)[:-1] + simplify(pts[k + 1:], tol)


def road_chain(end, blocked):
    path_ = astar(end, blocked)
    if not path_:
        return None
    goal = min(nodes, key=lambda p: math.dist(p, path_[-1]))
    pts = simplify([end] + path_[1:-1], 7.0)
    out = [pts[0]]
    for p in pts[1:]:
        k = int(math.dist(out[-1], p) // 60)
        out += [(out[-1][0] + (p[0] - out[-1][0]) * (i + 1) / (k + 1), out[-1][1] + (p[1] - out[-1][1]) * (i + 1) / (k + 1)) for i in range(k)] + [p]
    return out + [tuple(goal)]


farms, placed, new_roads, new_yards, new_buildings = [], [], [], [], []
blocked = np.zeros((gn, gn), bool)
for i, site in enumerate(SITES):
    target = min(nodes, key=lambda p: math.dist(p, site))
    alpha_t = math.atan2(target[1] - site[1], target[0] - site[0])
    found = None
    for k in range(80):
        seed = 1000 * (i + 1) + k
        lay = layout(seed)
        end = lay["road"][-1]
        phi = math.atan2(end[1], end[0]) - alpha_t + (k % 5 - 2) * 0.35
        court, road, slots = place(site, lay, phi)
        keep = check(court, slots, placed)
        if keep is None:
            continue
        b = blocked.copy()
        for s in keep:
            r, c = cell_of((s["wx"], s["wz"]))
            rad = int(math.hypot(s["l"], s["w"]) / 2 / ASTAR_CELL) + 1
            b[max(0, r - rad):r + rad + 1, max(0, c - rad):c + rad + 1] = True
        for p in court:
            r, c = cell_of(p)
            b[max(0, r - 1):r + 2, max(0, c - 1):c + 2] = True
        tail = road_chain(road[-1], b)
        if tail is None:
            continue
        found = (seed, lay, phi, court, road, keep, tail)
        break
    if not found:
        print(f"site {i + 1} {site}: no layout fits")
        continue
    seed, lay, phi, court, road, keep, tail = found
    chain = [{"x": round(x, 1), "z": round(z, 1), "w": ROAD_HALF, "m": None, "tension": 1} for x, z in road[:-1] + tail]
    new_roads.append(chain)
    new_yards.append([{"x": round(x, 1), "z": round(z, 1)} for x, z in court])
    base = float(ground(site[0], site[1]))
    parts = [{"type": q["kind"], "x": round(q["wx"], 2), "z": round(q["wz"], 2), "rot": round(-q["wyaw"], 4), "L": q["l"], "W": q["w"], "seed": (seed + q["j"] * 7919) & 0xFFFFFFFF, "dy": round(q["five"] - base - 0.1, 2)} for q in keep]
    new_buildings += [{**p, "x": p["x"], "z": p["z"]} for p in parts]
    farms.append({"id": i + 1, "x": site[0], "z": site[1], "seed": seed, "style": lay["style"], "turn": round(phi, 4), "parts": parts})
    placed.append(site)
    for s in keep:
        r, c = cell_of((s["wx"], s["wz"]))
        blocked[max(0, r - 2):r + 3, max(0, c - 2):c + 3] = True
    print(f"site {i + 1} {site}: seed {seed} {lay['style']}, {len(keep)}/{len(lay['slots'])} buildings, road {len(chain)} nodes")

# --- clearing
trees = np.frombuffer(base64.b64decode(d["treesBin"]), np.uint8)
trees = trees[:len(trees) // 7 * 7].reshape(-1, 7).copy()
tx = (trees[:, 0].astype(int) | trees[:, 1].astype(int) << 8) / 10 - half
tz = (trees[:, 2].astype(int) | trees[:, 3].astype(int) << 8) / 10 - half
tsx = trees[:, 5] / 100.0
tlow = np.array([LOW.get(k.split("/")[-1].rsplit(".", 1)[0], 3.0) for k in d["kinds"]])[trees[:, 6].clip(0, len(d["kinds"]) - 1)]
reach = 0.5 + tlow * tsx
drop = np.zeros(len(trees), bool)

cr = np.array(Image.open(io.BytesIO(base64.b64decode(d["coverWebp"]))).convert("RGB"))[..., 0].copy()
cc = (np.arange(size) + 0.5 - half).astype(np.float32)
CX, CZ = np.meshgrid(cc, cc)


def rect_dist(px, pz, b):
    lx, lz = px - b["x"], pz - b["z"]
    c, s = math.cos(b["rot"]), math.sin(b["rot"])
    return np.hypot(np.maximum(np.abs(lx * c + lz * s) - b["L"] / 2, 0), np.maximum(np.abs(-lx * s + lz * c) - b["W"] / 2, 0))


def clear(distfn, margin_trees, margin_cover, box):
    x0, z0, x1, z1 = box
    m = (tx > x0 - 12) & (tx < x1 + 12) & (tz > z0 - 12) & (tz < z1 + 12)
    idx = np.nonzero(m)[0]
    drop[idx[distfn(tx[idx], tz[idx]) <= margin_trees + reach[idx]]] = True
    c0, c1 = max(0, int(x0 + half) - 3), min(size, int(x1 + half) + 4)
    r0, r1 = max(0, int(z0 + half) - 3), min(size, int(z1 + half) + 4)
    sub = (slice(r0, r1), slice(c0, c1))
    cr[sub][distfn(CX[sub], CZ[sub]) <= margin_cover] = 0


for court in new_yards:
    poly = [(p["x"], p["z"]) for p in court]
    xs, zs = [p[0] for p in poly], [p[1] for p in poly]
    clear(lambda x, z, poly=poly: poly_dist(x, z, poly), 2.0, 1.5, (min(xs), min(zs), max(xs), max(zs)))
for b in new_buildings:
    r = math.hypot(b["L"], b["W"]) / 2
    clear(lambda x, z, b=b: rect_dist(x, z, b), 2.0, 1.5, (b["x"] - r, b["z"] - r, b["x"] + r, b["z"] + r))
for chain in new_roads:
    pts = [(n["x"], n["z"]) for n in chain]
    for a, b in zip(pts, pts[1:]):
        clear(lambda x, z, a=a, b=b: seg_dist(x, z, a, b) - ROAD_HALF, 1.0, 0.5, (min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1])))

print(f"cleared {int(drop.sum())} trees")
trees = trees[~drop]
d["treesBin"] = base64.b64encode(trees.tobytes()).decode()
buf = io.BytesIO()
Image.fromarray(cr).save(buf, "WEBP", quality=90, method=6, exact=True)
d["coverWebp"] = base64.b64encode(buf.getvalue()).decode()

d["roads"] += new_roads
d["gravelYards"] = new_yards
d["farms"] = farms
json.dump(d, open(path, "w"), separators=(",", ":"))
print("wrote", path)

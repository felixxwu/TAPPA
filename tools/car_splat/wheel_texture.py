# Makes a game wheel texture from a car scan's posed photos: picks a head-on frame, rectifies the wheel, centres it and makes it rotationally symmetric.
import argparse, json, os, sys
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.append(os.path.join(HERE, '..', 'car_scan'))
import cameras

TEX = 128
MID = 64.0
RIM_PX = 49.0
HUB_PX = 15.0
RING_PX = (46.0, 49.5)
SEAM_DEG = 4.0
SPOKE_PEAK = 4.0
SS = 4
LUMA = np.array([0.2126, 0.7152, 0.0722])

def polar():
    yy, xx = np.mgrid[0:TEX, 0:TEX].astype(float)
    dx, dy = xx - MID, yy - MID
    return dx, dy, np.hypot(dx, dy), np.degrees(np.arctan2(dy, dx)) % 360

def bilinear(img, x, y):
    h, w = img.shape[:2]
    x0 = np.floor(x).astype(int); y0 = np.floor(y).astype(int)
    fx, fy = x - x0, y - y0
    if img.ndim == 3:
        fx, fy = fx[..., None], fy[..., None]
    x0c, x1 = np.clip(x0, 0, w - 1), np.clip(x0 + 1, 0, w - 1)
    y0c, y1 = np.clip(y0, 0, h - 1), np.clip(y0 + 1, 0, h - 1)
    return img[y0c, x0c] * (1 - fx) * (1 - fy) + img[y0c, x1] * fx * (1 - fy) + img[y1, x0c] * (1 - fx) * fy + img[y1, x1] * fx * fy

def lin_of(v):
    v = v / 255.0
    return np.where(v <= 0.04045, v / 12.92, ((v + 0.055) / 1.055) ** 2.4)

def srgb_of(l):
    return 255.0 * np.where(l <= 0.0031308, 12.92 * l, 1.055 * np.clip(l, 0, None) ** (1 / 2.4) - 0.055)

def disc_grid(n):
    g = (np.arange(n) + 0.5) / n * 2 - 1
    return np.meshgrid(g, -g)

def plane(hub, R, s, X, Y):
    return np.stack([np.full(X.shape, hub[0]), hub[1] + s * R * X, hub[2] + R * Y], -1)

def project_colour(img, pose, pts):
    flat = pts.reshape(-1, 3)
    H, W = img.shape[:2]
    u, v, _, seen = cameras.project(flat, pose, (W, H))
    out = np.zeros((len(flat), 3))
    out[seen] = img[np.clip(v, 0, H - 1)[seen], np.clip(u, 0, W - 1)[seen]]
    return out.reshape(pts.shape), seen.reshape(pts.shape[:-1])

def rectify(img, pose, hub, R, s, n):
    X, Y = disc_grid(n)
    col, seen = project_colour(img, pose, plane(hub, R, s, X, Y))
    ok = seen & (X ** 2 + Y ** 2 <= 1)
    if not ok.any():
        raise ValueError('the wheel disc is not visible in this frame')
    lum = col @ LUMA
    return np.where(ok, lum, np.median(lum[ok])), ok

def circle(x, y):
    A = np.c_[2 * x, 2 * y, np.ones_like(x)]
    c = np.linalg.lstsq(A, x * x + y * y, rcond=None)[0]
    return c[0], c[1], np.sqrt(c[2] + c[0] ** 2 + c[1] ** 2)

def fit_rim(lum, ok):
    n = lum.shape[0]
    th = np.linspace(0, 2 * np.pi, 720, endpoint=False)
    rr = np.arange(0.5, 0.95, 0.004)
    cx = cy = 0.0
    for _ in range(6):
        x = cx + np.cos(th)[:, None] * rr
        y = cy + np.sin(th)[:, None] * rr
        D = np.gradient(bilinear(lum, (x + 1) / 2 * n - 0.5, (1 - y) / 2 * n - 0.5), axis=1)
        i = np.argmin(D, axis=1)
        ex, ey = x[np.arange(len(th)), i], y[np.arange(len(th)), i]
        valid = ok[np.clip(np.round((1 - ey) / 2 * n - 0.5).astype(int), 0, n - 1), np.clip(np.round((ex + 1) / 2 * n - 0.5).astype(int), 0, n - 1)]
        keep = valid
        for _ in range(4):
            if keep.sum() < 20:
                raise ValueError('too little of the rim is visible to fit a circle; pick another --frame')
            cx, cy, R = circle(ex[keep], ey[keep])
            res = np.hypot(ex - cx, ey - cy) - R
            keep = valid & (np.abs(res) < 2.5 * res[keep].std())
    return cx, cy, R

def centre_hub(img, pose, hub, R, s):
    for _ in range(4):
        lum, ok = rectify(img, pose, hub, R, s, 512)
        cx, cy, rim = fit_rim(lum, ok)
        hub = hub + np.array([0, s * R * cx, R * cy])
        if np.hypot(cx, cy) < 1e-3:
            break
    return hub, rim

def texture_scan(img, pose, hub, R, s, rim):
    c = (np.arange(TEX * SS) + 0.5) / SS - 0.5 - MID
    U, V = np.meshgrid(c, c)
    col, seen = project_colour(img, pose, plane(hub, R, s, U / RIM_PX * rim, -V / RIM_PX * rim))
    share = seen.reshape(TEX, SS, TEX, SS).mean((1, 3))
    return col.reshape(TEX, SS, TEX, SS, 3).mean((1, 3)) / np.maximum(share, 1e-9)[..., None], share

def facing(pose, hub):
    d = hub - np.array(pose['translation'], float)
    return abs(d[0]) / np.linalg.norm(d), float(np.linalg.norm(d))

def on_hub_side(pose, hub):
    cam = float(pose['translation'][0])
    return np.sign(cam) == np.sign(hub[0]) and abs(cam) > abs(hub[0])

def framed(pose, hub, R, size):
    W, H = size
    u, v, _, seen = cameras.project(np.array([hub, hub + [0, R, 0], hub + [0, 0, R]]), pose, size)
    if not seen[0]:
        return False
    r = 1.1 * np.hypot(u[1:] - u[0], v[1:] - v[0]).max()
    return min(u[0], W - u[0], v[0], H - v[0]) > r

def ranks(values, higher_better):
    order = np.argsort(-values if higher_better else values)
    r = np.empty(len(values))
    r[order] = np.arange(len(values))
    return r

def evidence(img, pose, hub, R, s):
    lum, ok = rectify(img, pose, hub, R, s, 256)
    X, Y = disc_grid(256)
    cover = ok.sum() / (X ** 2 + Y ** 2 <= 1).sum()
    lap = -4 * lum[1:-1, 1:-1] + lum[:-2, 1:-1] + lum[2:, 1:-1] + lum[1:-1, :-2] + lum[1:-1, 2:]
    m = ok[1:-1, 1:-1] & ok[:-2, 1:-1] & ok[2:, 1:-1] & ok[1:-1, :-2] & ok[1:-1, 2:]
    return cover, lap[m].var()

def load_frame(frames_dir, name):
    return np.asarray(Image.open(os.path.join(frames_dir, name)).convert('RGB'))

def pick_frame(poses, frames_dir, hub, R, s, min_facing=0.6, min_cover=0.95):
    rows = []
    for name, pose in poses.items():
        path = os.path.join(frames_dir, name)
        if not os.path.exists(path) or not on_hub_side(pose, hub):
            continue
        cos, dist = facing(pose, hub)
        if cos < min_facing or not framed(pose, hub, R, Image.open(path).size):
            continue
        try:
            cover, sharp = evidence(load_frame(frames_dir, name), pose, hub, R, s)
        except ValueError:
            continue
        if cover >= min_cover:
            rows.append((name, cos, dist, sharp, cover))
    if not rows:
        raise ValueError('no frame sees the wheel side-on with the hub clear of the edges; pass --frame')
    score = ranks(np.array([r[1] for r in rows]), True) + ranks(np.array([r[2] for r in rows]), False) + ranks(np.array([r[3] for r in rows]), True)
    return rows[int(np.argmin(score))]

def ring_profile(lum):
    th = np.linspace(0, 2 * np.pi, 1440, endpoint=False)
    ring = np.mean([bilinear(lum, MID + r * np.cos(th), MID + r * np.sin(th)) for r in np.arange(15, 46, 0.5)], 0)
    return ring - ring.mean()

def spoke_count(lum):
    F = np.abs(np.fft.rfft(ring_profile(lum)))
    n = 3 + int(np.argmax(F[3:13]))
    noise = np.median(F[3:41])
    if F[n] < SPOKE_PEAK * noise:
        raise ValueError('no clear spoke pattern in the rim; pass --spokes')
    return n, float(F[n] / noise)

def best_sector(lum, n):
    dx, dy, rad, ang = polar()
    gy, gx = np.gradient(lum)
    E = gx ** 2 + gy ** 2
    ann = (rad >= 20) & (rad <= 44)
    period = 360.0 / n
    scores = []
    for s0 in np.arange(0, period, 1.0):
        m = (ang - s0) % period
        scores.append(E[ann & (m >= SEAM_DEG) & (m <= period - SEAM_DEG)].mean())
    return float(np.argmax(scores))

def symmetrise(lin, s0, n):
    dx, dy, rad, ang = polar()
    period = 360.0 / n
    m = (ang - s0) % period
    t = np.clip((m - (period - SEAM_DEG)) / SEAM_DEG, 0, 1)
    t = (t * t * (3 - 2 * t))[..., None]
    a1, a2 = np.radians(s0 + m), np.radians(s0 + m - period)
    p1 = bilinear(lin, MID + rad * np.cos(a1), MID + rad * np.sin(a1))
    p2 = bilinear(lin, MID + rad * np.cos(a2), MID + rad * np.sin(a2))
    return (1 - t) * p1 + t * p2

def finish(rgb, tpl_rgb, w):
    dx, dy, rad, ang = polar()
    out = rgb.copy()
    b = np.floor(rad * 2).astype(int)
    for lo, hi in [(0, HUB_PX), RING_PX]:
        for bb in range(int(lo * 2), int(hi * 2)):
            m = b == bb
            if m.any():
                out[m] = np.median(rgb[m], axis=0)
    out = w[..., None] * out + (1 - w[..., None]) * tpl_rgb
    return np.clip(np.round(out), 0, 255).astype(np.uint8)

def symmetry_error(rgb, n):
    dx, dy, rad, ang = polar()
    t = 2 * np.pi / n
    rot = bilinear(rgb.astype(float), MID + dx * np.cos(t) - dy * np.sin(t), MID + dx * np.sin(t) + dy * np.cos(t))
    return float(np.abs(rot - rgb)[rad <= 48.5].mean())

def parse_hub(text):
    values = text.split(',')
    if len(values) != 3: raise ValueError(f'--hub needs exactly 3 numbers x,y,z, got {text!r}')
    return np.array([float(v) for v in values])

def spoke_arg(text):
    n = int(text)
    if not 2 <= n <= 36: raise argparse.ArgumentTypeError('give a spoke count from 2 to 36')
    return n

def frame_pose(poses, name, hub):
    if name not in poses: raise ValueError(f'--frame {name} is not in the poses file')
    if not on_hub_side(poses[name], hub): raise ValueError(f'--frame {name} is on the other side of the car from the hub')
    return poses[name]

def main():
    ap = argparse.ArgumentParser(description='Make a symmetric game wheel texture from a car scan.')
    ap.add_argument('--poses', required=True)
    ap.add_argument('--frames', required=True, help='directory of the frames the poses refer to')
    ap.add_argument('--hub', required=True, help='wheel centre x,y,z in the space of the poses; write it as --hub=-0.8,1.3,0.3')
    ap.add_argument('--frame', help='frame name to use instead of the auto-picked head-on frame')
    ap.add_argument('--spokes', type=spoke_arg, help='spoke count to use instead of detecting it')
    ap.add_argument('--radius', type=float, default=0.30, help='disc radius in metres, around the tyre edge')
    ap.add_argument('--template', required=True, help='128px RGBA wheel supplying the tyre and alpha')
    ap.add_argument('-o', '--out', required=True)
    a = ap.parse_args()

    tpl = np.asarray(Image.open(a.template).convert('RGBA')).astype(float)
    if tpl.shape != (TEX, TEX, 4): raise ValueError(f'--template must be {TEX}x{TEX}, got {tpl.shape[1]}x{tpl.shape[0]}')
    poses = json.load(open(a.poses))
    hub = parse_hub(a.hub)
    s = 1.0 if hub[0] > 0 else -1.0
    R = a.radius

    if a.frame:
        name = a.frame
        cos, dist = facing(frame_pose(poses, name, hub), hub)
        cover, sharp = evidence(load_frame(a.frames, name), poses[name], hub, R, s)
    else:
        name, cos, dist, sharp, cover = pick_frame(poses, a.frames, hub, R, s)
    print(f'frame {name}: facing {cos:.2f}, camera {dist:.2f} m away, disc coverage {cover:.2f}, sharpness {sharp:.1f}')

    pose = poses[name]
    img = load_frame(a.frames, name)
    hub_c, rim = centre_hub(img, pose, hub, R, s)
    print(f'wheel centre moved {1000 * np.linalg.norm(hub_c - hub):.1f} mm, rim radius {1000 * rim * R:.0f} mm')
    scan, valid = texture_scan(img, pose, hub_c, R, s, rim)

    dx, dy, rad, ang = polar()
    w = np.clip(49.5 - rad, 0, 1)
    wgt = (w * valid)[..., None]
    rc = wgt * scan + (1 - wgt) * tpl[..., :3]
    print(f'scan covers {100 * valid[rad <= RIM_PX].mean():.1f}% of the rim disc')

    lum = rc @ LUMA
    if a.spokes:
        n = a.spokes
        print(f'spokes N={n} (given)')
    else:
        n, peak = spoke_count(lum)
        print(f'spokes N={n}: harmonic is {peak:.1f}x the median harmonic')

    s0 = best_sector(lum, n)
    sym = finish(srgb_of(symmetrise(lin_of(rc), s0, n)), tpl[..., :3], w)
    before_err, err = symmetry_error(rc, n), symmetry_error(sym, n)
    print(f'sharpest sector starts at {s0:.0f} deg; symmetry error {before_err:.2f} -> {err:.2f} of 255 (mean abs diff after rotating 360/{n} deg; the right --spokes gives the lowest first number)')

    rgba = np.dstack([sym, tpl[..., 3].astype(np.uint8)])
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    Image.fromarray(rgba).save(a.out)
    before = np.clip(np.round(rc), 0, 255).astype(np.uint8)
    strip = np.concatenate([before, sym, tpl[..., :3].astype(np.uint8)], 1)
    compare = os.path.splitext(a.out)[0] + '_compare.png'
    Image.fromarray(np.repeat(np.repeat(strip, 2, 0), 2, 1)).save(compare)
    print(f'wrote {a.out} and {compare}')

if __name__ == '__main__':
    try:
        main()
    except (ValueError, FileNotFoundError) as e:
        sys.exit(f'error: {e}')

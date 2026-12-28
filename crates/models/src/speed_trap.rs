//! The roadside furniture of a speed trap (Gatso camera, limit sign, road ticks), generated so a whole stage's worth merges into one mesh.

use crate::prims::{circle_geo, compose, cylinder_geo, shape_geo, Outline, Scene, IDENTITY, V};
use crate::Mesh;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Detail {
    Near,
    Far,
}

pub const MAX_MPH: u32 = 199;
pub const TICK_GAP_M: f64 = 1.8;

const GREY: &str = "#c9cac6";
const POST: &str = "#c3c6bd";
const DARK: &str = "#3b393e";
const YELLOW: &str = "#fbb41f";
const ORANGE: &str = "#dc6a1b";
const BLACK: &str = "#14161c";

const PX: f64 = 1.25 / 290.0;
const FACE_LEFT: f64 = -1.975;
const FACE_TOP: f64 = 3.737;
const FACE_W: f64 = 320.0;
const FACE_H: f64 = 262.0;
const BOX_DEEP: f64 = 0.5;
const RIVETS: [[f64; 2]; 9] = [[15., 21.], [287., 20.], [61., 110.], [153., 110.], [249., 112.], [294., 140.], [66., 180.], [157., 182.], [30., 243.]];

fn block(s: &mut Scene, x: [f64; 2], y: [f64; 2], z: [f64; 2], col: &str) {
    s.bx(&IDENTITY, (x[1] - x[0], y[1] - y[0], z[1] - z[0]), ((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0, (z[0] + z[1]) / 2.0), col);
}

fn on_face(u: f64, v: f64) -> [f64; 2] {
    [FACE_LEFT + u * PX, FACE_TOP - v * PX]
}

fn panel(s: &mut Scene, layer: u32, corners: &[[f64; 2]], col: &str) {
    let pts: Vec<[f64; 2]> = corners.iter().map(|&[u, v]| on_face(u, v)).collect();
    let z = BOX_DEEP / 2.0 + layer as f64 * 0.006;
    s.emit(&shape_geo(Outline::from_points(&pts)), &compose([0.0, 0.0, z], [0.0; 3], 1.0), &[col], None);
}

fn rect(s: &mut Scene, layer: u32, [u0, v0, u1, v1]: [f64; 4], col: &str) {
    panel(s, layer, &[[u0, v0], [u1, v0], [u1, v1], [u0, v1]], col);
}

fn dot(s: &mut Scene, layer: u32, [u, v]: [f64; 2], r: f64, seg: usize, col: &str) {
    let [x, y] = on_face(u, v);
    let z = BOX_DEEP / 2.0 + layer as f64 * 0.006;
    s.emit(&circle_geo(r * PX, seg), &compose([x, y, z], [0.0; 3], 1.0), &[col], None);
}

pub fn gatso(detail: Detail) -> Mesh {
    let mut s = Scene::default();
    let near = detail == Detail::Near;
    let [right, bottom] = on_face(FACE_W, FACE_H);
    let half = BOX_DEEP / 2.0;

    block(&mut s, [-0.265, 0.265], [0.0, 2.8], [-0.265, 0.265], POST);
    block(&mut s, [-0.3, 0.3], [2.8, 2.88], [-0.3, 0.3], DARK);
    block(&mut s, [-1.31, -1.09], [1.85, 2.35], [-0.11, 0.11], GREY);
    if near {
        let arm = Outline::from_points(&[[-1.31, 1.853], [-1.09, 2.082], [-0.263, 2.194], [-0.263, 1.953], [-1.284, 1.828]]);
        s.extrude(&IDENTITY, arm, 0.22, (0.0, 0.0, 0.0), GREY, 0.0);
        block(&mut s, [-1.4, -1.03], [2.3, bottom], [-0.16, 0.16], "#8e928b");
    } else {
        block(&mut s, [-1.2, -0.265], [1.9, 2.15], [-0.11, 0.11], GREY);
    }
    block(&mut s, [FACE_LEFT, right], [bottom, FACE_TOP], [-half, half], GREY);
    block(&mut s, [FACE_LEFT - 0.155, right + 0.12], [FACE_TOP, FACE_TOP + 0.06], [-half - 0.05, half + 0.17], "#cfd0ca");

    rect(&mut s, 1, [5.0, 5.0, FACE_W - 5.0, FACE_H - 5.0], YELLOW);
    panel(&mut s, 2, &[[5.0, 5.0], [314.0, 5.0], [300.0, 80.0], [5.0, 84.0]], ORANGE);
    if near {
        rect(&mut s, 3, [55.0, 14.0, 133.0, 72.0], "#8c4a1c");
        rect(&mut s, 4, [63.0, 19.0, 128.0, 66.0], BLACK);
        rect(&mut s, 3, [38.0, 108.0, 272.0, 163.0], "#c5c5c1");
        panel(&mut s, 3, &[[176.0, 180.0], [312.0, 180.0], [312.0, 252.0], [210.0, 254.0]], "#777a76");
        panel(&mut s, 4, &[[187.0, 188.0], [296.0, 188.0], [306.0, 246.0], [215.0, 247.0]], "#2c2e2c");
        dot(&mut s, 5, [275.0, 220.0], 25.0, 10, "#59604f");
        dot(&mut s, 6, [275.0, 220.0], 18.0, 10, "#aeb79c");
        dot(&mut s, 7, [269.0, 213.0], 7.0, 6, "#eef3dc");
        for [u, v] in RIVETS {
            dot(&mut s, 3, [u + 1.0, v + 2.0], 5.0, 6, "#8a5a14");
            dot(&mut s, 4, [u, v], 4.0, 6, "#e4e4dc");
        }
    } else {
        rect(&mut s, 3, [55.0, 14.0, 133.0, 72.0], BLACK);
        rect(&mut s, 3, [200.0, 188.0, 305.0, 250.0], "#2c2e2c");
    }
    s.mesh
}

const DIGIT_BOLD: f64 = 0.3;

pub fn flash() -> Mesh {
    let mut s = Scene::default();
    let [x, y] = on_face(256.0, 214.0);
    let rays: Vec<[f64; 2]> = (0..FLASH_RAYS * 2)
        .map(|i| {
            let reach = [FLASH_CORE_M, FLASH_RAY_M, FLASH_CORE_M, FLASH_RAY_M * 0.6][i % 4];
            let (sin, cos) = (std::f64::consts::PI * i as f64 / FLASH_RAYS as f64).sin_cos();
            [cos * reach, sin * reach]
        })
        .collect();
    s.emit(&shape_geo(Outline::from_points(&rays)), &compose([x, y, BOX_DEEP / 2.0 + 0.08], [0.0; 3], 1.0), &["#fff"], None);
    s.mesh.col.fill(FLASH_GLOW);
    s.mesh
}

const FLASH_GLOW: f32 = 30.0;
const FLASH_RAYS: usize = 12;
const FLASH_CORE_M: f64 = 0.9;
const FLASH_RAY_M: f64 = 3.2;

const SIGN_Y: f64 = 2.4;
const SIGN_R: f64 = 0.72;
const RING_R: f64 = 0.705;
const FACE_R: f64 = 0.535;
const DIGIT_W: f64 = 0.26;
const DIGIT_H: f64 = 0.525;
const DIGIT_GAP: f64 = 0.05;

const NEAR_DIGITS: [[u8; 7]; 10] = [
    [14, 17, 17, 17, 17, 17, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 2, 4, 8, 31],
    [30, 1, 1, 14, 1, 1, 30],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 30, 1, 1, 17, 14],
    [6, 8, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 8, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 2, 12],
];

const FAR_DIGITS: [[u8; 5]; 10] = [[7, 5, 5, 5, 7], [2, 6, 2, 2, 7], [7, 1, 7, 4, 7], [7, 1, 7, 1, 7], [5, 5, 7, 1, 1], [7, 4, 7, 1, 7], [7, 4, 7, 5, 7], [7, 1, 1, 1, 1], [7, 5, 7, 5, 7], [7, 5, 7, 1, 7]];

fn blocks(rows: &[u8], cols: usize) -> Vec<[usize; 4]> {
    let mut out: Vec<[usize; 4]> = Vec::new();
    for (row, &bits) in rows.iter().enumerate() {
        let lit = |c: usize| c < cols && bits >> (cols - 1 - c) & 1 == 1;
        let mut c = 0;
        while c < cols {
            let w = (c..).take_while(|&k| lit(k)).count();
            if w > 0 {
                match out.iter_mut().find(|b| b[0] == c && b[2] == w && b[1] + b[3] == row) {
                    Some(above) => above[3] += 1,
                    None => out.push([c, row, w, 1]),
                }
            }
            c += w.max(1);
        }
    }
    out
}

fn disc(s: &mut Scene, r: f64, z: f64, turn: f64, seg: usize, col: &str) {
    s.emit(&circle_geo(r, seg), &compose([0.0, SIGN_Y, z], [0.0, turn, 0.0], 1.0), &[col], None);
}

pub fn limit_sign(mph: u32, detail: Detail) -> Mesh {
    let mut s = Scene::default();
    let near = detail == Detail::Near;
    let (seg, sides) = if near { (24, 8) } else { (10, 4) };
    s.emit(&cylinder_geo(0.05, 0.05, SIGN_Y, sides), &compose([0.0, SIGN_Y / 2.0, -0.06], [0.0; 3], 1.0), &["#8b8f8c"], None);
    disc(&mut s, SIGN_R, -0.01, std::f64::consts::PI, seg, "#8b8f8c");
    disc(&mut s, SIGN_R, 0.01, 0.0, seg, "#fff");
    disc(&mut s, RING_R, 0.016, 0.0, seg, "#cf1f22");
    disc(&mut s, FACE_R, 0.022, 0.0, seg, "#fff");

    let digits: Vec<usize> = mph.clamp(1, MAX_MPH).to_string().bytes().map(|b| (b - b'0') as usize).collect();
    let width = digits.len() as f64 * (DIGIT_W + DIGIT_GAP) - DIGIT_GAP;
    for (i, &d) in digits.iter().enumerate() {
        let left = -width / 2.0 + i as f64 * (DIGIT_W + DIGIT_GAP);
        let (rows, cols): (&[u8], usize) = if near { (&NEAR_DIGITS[d], 5) } else { (&FAR_DIGITS[d], 3) };
        let (cw, ch) = (DIGIT_W / cols as f64, DIGIT_H / rows.len() as f64);
        for [c, r, w, h] in blocks(rows, cols) {
            let bold = if near { DIGIT_BOLD * cw } else { 0.0 };
            let (x0, x1) = (left + c as f64 * cw - bold, left + (c + w) as f64 * cw + bold);
            let (y1, y0) = (SIGN_Y + DIGIT_H / 2.0 - r as f64 * ch + bold, SIGN_Y + DIGIT_H / 2.0 - (r + h) as f64 * ch - bold);
            let quad = shape_geo(Outline::from_points(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]]));
            s.emit(&quad, &compose([0.0, 0.0, 0.028], [0.0; 3], 1.0), &["#111"], None);
        }
    }
    s.mesh
}

const TICK_OFFSET: f64 = 0.22;
const TICK_SHORT: f64 = 0.13;
const TICK_LONG: f64 = 0.28;
const TICK_THICK_M: f64 = 0.26;
const TICK_LIFT_M: f64 = 0.04;

pub fn road_ticks(points: &[[f64; 2]], width_m: f64, height: &dyn Fn(f64, f64) -> f64) -> Mesh {
    let mut s = Scene::default();
    let (mut walked, mut next, mut count) = (0.0, 0.0, 0);
    for leg in points.windows(2) {
        let (dx, dz) = (leg[1][0] - leg[0][0], leg[1][1] - leg[0][1]);
        let len = dx.hypot(dz);
        if len == 0.0 {
            continue;
        }
        let (fx, fz) = (dx / len, dz / len);
        while next <= walked + len + 1e-9 {
            let t = next - walked;
            let half = width_m * if count % 5 == 0 { TICK_LONG } else { TICK_SHORT } / 2.0;
            let corner = |along: f64, across: f64| {
                let right = width_m * TICK_OFFSET + across;
                let (x, z) = (leg[0][0] + fx * (t + along) - fz * right, leg[0][1] + fz * (t + along) + fx * right);
                [x, height(x, z) + TICK_LIFT_M, z]
            };
            let (b, f) = (-TICK_THICK_M / 2.0, TICK_THICK_M / 2.0);
            let quad = [(b, -half), (f, -half), (f, half), (b, -half), (f, half), (b, half)].map(|(along, across)| V { p: corner(along, across), n: [0.0, 1.0, 0.0], mat: 0 });
            s.emit(&quad, &IDENTITY, &["#deded2"], None);
            next += TICK_GAP_M;
            count += 1;
        }
        walked += len;
    }
    s.mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::detail_uv;
    use std::collections::HashSet;

    const BOTH: [Detail; 2] = [Detail::Near, Detail::Far];

    fn points(m: &Mesh) -> impl Iterator<Item = [f64; 3]> + '_ {
        m.pos.chunks(3).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64])
    }

    fn whole(m: &Mesh) {
        assert_eq!(m.nrm.len(), m.pos.len());
        assert_eq!(m.col.len(), m.pos.len());
        assert_eq!(m.uv.len() / 2, m.pos.len() / 3);
        assert!(m.uv.chunks(2).all(|uv| uv == detail_uv("white")), "only vertex colours show, so it merges with the level's atlas");
    }

    #[test]
    fn the_camera_stands_on_the_ground_with_its_box_left_of_the_post_and_is_cheaper_far_away() {
        let [near, far] = BOTH.map(gatso);
        for m in [&near, &far] {
            whole(m);
            assert!(points(m).map(|p| p[1]).fold(f64::MAX, f64::min).abs() < 1e-6);
            assert!(points(m).filter(|p| p[1] > 3.0).all(|p| p[0] < -0.4));
        }
        assert!(far.tris() * 2 < near.tris());
    }

    #[test]
    fn every_limit_reads_differently_and_stays_inside_the_red_ring() {
        for detail in BOTH {
            let mut seen = HashSet::new();
            for mph in 1..=MAX_MPH {
                let m = limit_sign(mph, detail);
                whole(&m);
                let digits: Vec<[f64; 3]> = points(&m).zip(m.col.chunks(3)).filter(|(_, c)| c[0] < 0.1).map(|(p, _)| p).collect();
                assert!(!digits.is_empty());
                assert!(digits.iter().all(|p| p[0].hypot(p[1] - SIGN_Y) < FACE_R), "{mph} spills over the ring");
                assert!(seen.insert(m.pos.iter().map(|v| v.to_bits()).collect::<Vec<_>>()), "{mph} looks like another number");
            }
        }
        assert!(limit_sign(88, Detail::Far).tris() < limit_sign(88, Detail::Near).tris());
    }

    #[test]
    fn ticks_lie_right_of_centre_across_the_road_and_every_fifth_is_longer() {
        let road = [[0.0, 0.0], [0.0, -5.0], [0.0, -18.0]];
        let m = road_ticks(&road, 6.0, &|_, _| 1.0);
        whole(&m);
        assert_eq!(m.tris(), 2 * 11);
        assert!(points(&m).all(|p| p[0] > 0.0 && (p[1] - 1.0 - TICK_LIFT_M).abs() < 1e-6));
        let lengths: Vec<f64> = m.pos.chunks(18).map(|t| {
            let xs = t.chunks(3).map(|p| p[0] as f64);
            xs.clone().fold(f64::MIN, f64::max) - xs.fold(f64::MAX, f64::min)
        }).collect();
        for (i, len) in lengths.iter().enumerate() {
            let want = 6.0 * if i % 5 == 0 { TICK_LONG } else { TICK_SHORT };
            assert!((len - want).abs() < 2e-3, "tick {i} is {len} long");
        }
    }

    #[test]
    fn ticks_turn_with_the_road() {
        let m = road_ticks(&[[0.0, 0.0], [20.0, 0.0]], 6.0, &|_, _| 0.0);
        assert!(points(&m).all(|p| p[2] > 0.0), "driving toward +x, right is +z");
    }
}

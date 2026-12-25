//! The designed sponsor adverts (fence banners and gazebo valances) packed into the right half of the shared building atlas, beside the strips.

use crate::buildings::{Cell, ATLAS_W, STRIP_W};

const GUTTER: usize = 2;
const COLUMN_X: usize = STRIP_W + GUTTER;
const COLUMN_W: usize = STRIP_W - 2 * GUTTER;

const PICTURES: [(u32, &str, &[u8]); 37] = [
    (5, "Dylife Quarry", include_bytes!("../../../models/start_lines/adverts/5-dylife-quarry-banner.png")),
    (5, "Llyn Water", include_bytes!("../../../models/start_lines/adverts/5-llyn-water-banner.png")),
    (5, "Kite Brakes", include_bytes!("../../../models/start_lines/adverts/5-kite-brakes-banner.png")),
    (5, "Clywedog Tyres", include_bytes!("../../../models/start_lines/adverts/5-clywedog-tyres-banner.png")),
    (5, "Hafren Hire", include_bytes!("../../../models/start_lines/adverts/5-hafren-hire-valance.png")),
    (5, "Llyn Water", include_bytes!("../../../models/start_lines/adverts/5-llyn-water-valance.png")),
    (5, "Kite Brakes", include_bytes!("../../../models/start_lines/adverts/5-kite-brakes-big-valance.png")),
    (8, "Maesnant Tuning", include_bytes!("../../../models/start_lines/adverts/8-maesnant-tuning-banner.png")),
    (8, "Gethin Autos", include_bytes!("../../../models/start_lines/adverts/8-gethin-autos-banner.png")),
    (8, "Draig Oils", include_bytes!("../../../models/start_lines/adverts/8-draig-oils-banner.png")),
    (8, "Severn Motors", include_bytes!("../../../models/start_lines/adverts/8-severn-motors-banner.png")),
    (8, "Severn Motors", include_bytes!("../../../models/start_lines/adverts/8-severn-motors-valance.png")),
    (8, "Maesnant Tuning", include_bytes!("../../../models/start_lines/adverts/8-maesnant-tuning-valance.png")),
    (8, "Gethin Autos", include_bytes!("../../../models/start_lines/adverts/8-gethin-autos-big-valance.png")),
    (12, "Valley Radio", include_bytes!("../../../models/start_lines/adverts/12-valley-radio-banner.png")),
    (12, "Kite Brakes", include_bytes!("../../../models/start_lines/adverts/12-kite-brakes-banner.png")),
    (12, "Maesnant Tuning", include_bytes!("../../../models/start_lines/adverts/12-maesnant-tuning-banner.png")),
    (12, "Hafren Hire", include_bytes!("../../../models/start_lines/adverts/12-hafren-hire-banner.png")),
    (12, "Mid-Wales Fuels", include_bytes!("../../../models/start_lines/adverts/12-mid-wales-fuels-banner.png")),
    (12, "Kite Brakes", include_bytes!("../../../models/start_lines/adverts/12-kite-brakes-big-valance.png")),
    (12, "Valley Radio", include_bytes!("../../../models/start_lines/adverts/12-valley-radio-big-valance.png")),
    (12, "Kite Brakes", include_bytes!("../../../models/start_lines/adverts/12-kite-brakes-valance.png")),
    (15, "Dylife Quarry", include_bytes!("../../../models/start_lines/adverts/15-dylife-quarry-banner.png")),
    (15, "Hafren Hire", include_bytes!("../../../models/start_lines/adverts/15-hafren-hire-banner.png")),
    (15, "Severn Motors", include_bytes!("../../../models/start_lines/adverts/15-severn-motors-banner.png")),
    (15, "Valley Radio", include_bytes!("../../../models/start_lines/adverts/15-valley-radio-banner.png")),
    (15, "Maesnant Tuning", include_bytes!("../../../models/start_lines/adverts/15-maesnant-tuning-banner.png")),
    (15, "Maesnant Tuning", include_bytes!("../../../models/start_lines/adverts/15-maesnant-tuning-valance.png")),
    (15, "Valley Radio", include_bytes!("../../../models/start_lines/adverts/15-valley-radio-valance.png")),
    (15, "Severn Motors", include_bytes!("../../../models/start_lines/adverts/15-severn-motors-valance.png")),
    (21, "Hafren Hire", include_bytes!("../../../models/start_lines/adverts/21-hafren-hire-banner.png")),
    (21, "Llyn Water", include_bytes!("../../../models/start_lines/adverts/21-llyn-water-banner.png")),
    (21, "Severn Motors", include_bytes!("../../../models/start_lines/adverts/21-severn-motors-banner.png")),
    (21, "Clywedog Tyres", include_bytes!("../../../models/start_lines/adverts/21-clywedog-tyres-banner.png")),
    (21, "Hafren Hire", include_bytes!("../../../models/start_lines/adverts/21-hafren-hire-valance.png")),
    (21, "Kite Brakes", include_bytes!("../../../models/start_lines/adverts/21-kite-brakes-valance.png")),
    (21, "Severn Motors", include_bytes!("../../../models/start_lines/adverts/21-severn-motors-valance.png")),
];

#[derive(Clone, Copy)]
struct Placed {
    seed: u32,
    sponsor: &'static str,
    aspect: f64,
    cell: Cell,
}

static PLACED: [Placed; PICTURES.len()] = place();

const fn header_u32(png: &[u8], at: usize) -> usize {
    u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]) as usize
}

const fn place() -> [Placed; PICTURES.len()] {
    let mut out = [Placed { seed: 0, sponsor: "", aspect: 0.0, cell: Cell { x: 0, y: 0, w: 0, h: 0 } }; PICTURES.len()];
    let mut y = GUTTER;
    let mut i = 0;
    while i < PICTURES.len() {
        let (seed, sponsor, png) = PICTURES[i];
        let (w, h) = (header_u32(png, 16), header_u32(png, 20));
        let (cw, ch) = if w > COLUMN_W { (COLUMN_W, (h * COLUMN_W + w / 2) / w) } else { (w, h) };
        out[i] = Placed { seed, sponsor, aspect: w as f64 / h as f64, cell: Cell { x: COLUMN_X, y, w: cw, h: ch } };
        y += ch + GUTTER;
        i += 1;
    }
    out
}

fn decode(png: &[u8]) -> (usize, usize, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("advert picture");
    let mut buf = vec![0; reader.output_buffer_size().expect("advert picture")];
    let info = reader.next_frame(&mut buf).expect("advert picture");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    (info.width as usize, info.height as usize, buf)
}

fn span(i: usize, from: usize, to: usize) -> (usize, usize) {
    let a = i * from / to;
    (a, ((i + 1) * from / to).max(a + 1))
}

fn shrink(rgba: &[u8], (w, h): (usize, usize), (nw, nh): (usize, usize)) -> Vec<u8> {
    let mut out = vec![0; nw * nh * 4];
    for y in 0..nh {
        let (y0, y1) = span(y, h, nh);
        for x in 0..nw {
            let (x0, x1) = span(x, w, nw);
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    for (k, s) in sum.iter_mut().enumerate() {
                        *s += rgba[(sy * w + sx) * 4 + k] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            for (k, s) in sum.iter().enumerate() {
                out[(y * nw + x) * 4 + k] = ((s + n / 2) / n) as u8;
            }
        }
    }
    out
}

pub fn cell(seed: u32, sponsor: &str, aspect: f64) -> Option<Cell> {
    PLACED.iter().find(|p| p.seed == seed && p.sponsor == sponsor && (p.aspect - aspect).abs() < 0.01 * aspect).map(|p| p.cell)
}

pub fn paint(px: &mut [u8]) {
    for (&(_, _, png), Placed { cell, .. }) in PICTURES.iter().zip(&PLACED) {
        let (w, h, mut rgba) = decode(png);
        if (w, h) != (cell.w, cell.h) {
            rgba = shrink(&rgba, (w, h), (cell.w, cell.h));
        }
        for (row, src) in rgba.chunks_exact(cell.w * 4).enumerate() {
            let dst = ((cell.y + row) * ATLAS_W + cell.x) * 4;
            px[dst..dst + src.len()].copy_from_slice(src);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::ATLAS_H;

    #[test]
    fn the_pictures_fit_the_advert_column_without_overlap() {
        let cells: Vec<Cell> = PLACED.iter().map(|p| p.cell).collect();
        for c in &cells {
            assert!(c.x >= STRIP_W && c.x + c.w <= ATLAS_W && c.y + c.h <= ATLAS_H, "{c:?} leaves the column");
        }
        for (i, a) in cells.iter().enumerate() {
            for b in &cells[i + 1..] {
                assert!(a.y + a.h <= b.y || b.y + b.h <= a.y, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn every_picture_is_placed_at_the_shape_it_decodes_to() {
        for (&(seed, sponsor, png), p) in PICTURES.iter().zip(&PLACED) {
            let (w, h, _) = decode(png);
            assert_eq!((p.seed, p.sponsor, p.aspect), (seed, sponsor, w as f64 / h as f64));
        }
    }

    #[test]
    fn an_advert_is_painted_upright_in_its_cell() {
        let mut px = vec![0u8; ATLAS_W * ATLAS_H * 4];
        paint(&mut px);
        let c = cell(5, "Dylife Quarry", 352.0 / 128.0).unwrap();
        let (w, h, src) = decode(include_bytes!("../../../models/start_lines/adverts/5-dylife-quarry-banner.png"));
        assert_eq!((c.w, c.h), (w, h));
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w / 3, h / 2)] {
            let atlas = (c.y + y) * ATLAS_W + c.x + x;
            let picture = y * w + x;
            assert_eq!(px[atlas * 4..atlas * 4 + 4], src[picture * 4..picture * 4 + 4], "texel ({x}, {y})");
        }
    }

    #[test]
    fn a_wide_valance_is_scaled_into_the_column_keeping_its_shape() {
        let aspect = 1418.0 / 128.0;
        let c = cell(5, "Hafren Hire", aspect).unwrap();
        assert_eq!(c.w, COLUMN_W);
        assert!((c.w as f64 / c.h as f64 / aspect - 1.0).abs() < 0.02, "{c:?}");
    }

    #[test]
    fn a_sponsor_has_no_picture_at_a_shape_it_was_not_drawn_at() {
        assert!(cell(5, "Dylife Quarry", 1.0).is_none());
        assert!(cell(5, "Severn Motors", 352.0 / 128.0).is_none());
    }
}

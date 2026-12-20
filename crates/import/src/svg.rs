//! Renders the project's simple icon SVGs (path, circle, rect, strokes and fills, group transforms) to straight-alpha RGBA pixels.

use crate::texture::Image;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    closing: bool,
    self_closing: bool,
}

impl Tag<'_> {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)
    }

    fn num(&self, k: &str) -> f32 {
        self.attr(k).and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0)
    }
}

fn tags(text: &str) -> Vec<Tag<'_>> {
    let mut out = Vec::new();
    for chunk in text.split('<').skip(1) {
        let body = chunk.split('>').next().unwrap_or("");
        if body.starts_with('?') || body.starts_with('!') {
            continue;
        }
        let closing = body.starts_with('/');
        let self_closing = body.ends_with('/');
        let body = body.trim_start_matches('/').trim_end_matches('/');
        let (name, mut rest) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
        let mut attrs = Vec::new();
        while let Some((k, after)) = rest.split_once('=') {
            let after = after.trim_start();
            let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
            let Some((v, tail)) = after[1..].split_once(q) else { break };
            attrs.push((k.trim(), v));
            rest = tail;
        }
        out.push(Tag { name, attrs, closing, self_closing });
    }
    out
}

fn color(s: &str) -> Option<Color> {
    let h = s.trim().strip_prefix('#')?;
    let (r, g, b) = match h.len() {
        3 => (u8::from_str_radix(&h[0..1].repeat(2), 16).ok()?, u8::from_str_radix(&h[1..2].repeat(2), 16).ok()?, u8::from_str_radix(&h[2..3].repeat(2), 16).ok()?),
        6 => (u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?),
        _ => return None,
    };
    Some(Color::from_rgba8(r, g, b, 255))
}

fn transform(s: &str) -> Transform {
    let mut t = Transform::identity();
    for part in s.split(')').filter(|p| !p.trim().is_empty()) {
        let Some((name, args)) = part.split_once('(') else { continue };
        let a: Vec<f32> = args.split(|c: char| c == ',' || c.is_whitespace()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
        let step = match name.trim() {
            "translate" => Transform::from_translate(a[0], *a.get(1).unwrap_or(&0.0)),
            "scale" => Transform::from_scale(a[0], *a.get(1).unwrap_or(&a[0])),
            _ => Transform::identity(),
        };
        t = t.pre_concat(step);
    }
    t
}

fn numbers(s: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut Vec<f32>| {
        if let Ok(v) = cur.parse() {
            out.push(v);
        }
        cur.clear();
    };
    for c in s.chars() {
        match c {
            '0'..='9' => cur.push(c),
            '.' => {
                if cur.contains('.') {
                    flush(&mut cur, &mut out);
                }
                cur.push(c)
            }
            '-' | '+' => {
                flush(&mut cur, &mut out);
                cur.push(c)
            }
            _ => flush(&mut cur, &mut out),
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn arc(pb: &mut PathBuilder, from: (f32, f32), rx: f32, ry: f32, rot: f32, large: bool, sweep: bool, to: (f32, f32)) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        pb.line_to(to.0, to.1);
        return;
    }
    let (sin, cos) = rot.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x1, y1) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let lambda = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let k = (num / den).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (cos * cx1 - sin * cy1 + (from.0 + to.0) / 2.0, sin * cx1 + cos * cy1 + (from.1 + to.1) / 2.0);
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let start = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut delta = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
    if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    }
    let steps = (delta.abs() / (std::f32::consts::FRAC_PI_2)).ceil().max(1.0) as usize;
    let seg = delta / steps as f32;
    let t = 4.0 / 3.0 * (seg / 4.0).tan();
    let point = |a: f32| (cos * rx * a.cos() - sin * ry * a.sin() + cx, sin * rx * a.cos() + cos * ry * a.sin() + cy);
    let deriv = |a: f32| (-cos * rx * a.sin() - sin * ry * a.cos(), -sin * rx * a.sin() + cos * ry * a.cos());
    for i in 0..steps {
        let (a0, a1) = (start + seg * i as f32, start + seg * (i + 1) as f32);
        let (p0, p1, d0, d1) = (point(a0), point(a1), deriv(a0), deriv(a1));
        pb.cubic_to(p0.0 + t * d0.0, p0.1 + t * d0.1, p1.0 - t * d1.0, p1.1 - t * d1.1, if i + 1 == steps { to.0 } else { p1.0 }, if i + 1 == steps { to.1 } else { p1.1 });
    }
}

fn path(d: &str) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let (mut cur, mut start) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    let mut rest = d;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic()) {
        let cmd = rest.as_bytes()[i] as char;
        let end = rest[i + 1..].find(|c: char| c.is_ascii_alphabetic()).map_or(rest.len(), |e| e + i + 1);
        let args = numbers(&rest[i + 1..end]);
        rest = &rest[end..];
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { cur } else { (0.0, 0.0) };
        let per = match cmd.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => 0,
        };
        if per == 0 {
            pb.close();
            cur = start;
            continue;
        }
        for (n, a) in args.chunks_exact(per).enumerate() {
            let (ox, oy) = if rel { cur } else { (ox, oy) };
            match cmd.to_ascii_uppercase() {
                'M' if n == 0 => {
                    cur = (a[0] + ox, a[1] + oy);
                    start = cur;
                    pb.move_to(cur.0, cur.1);
                }
                'M' | 'L' => {
                    cur = (a[0] + ox, a[1] + oy);
                    pb.line_to(cur.0, cur.1);
                }
                'H' => {
                    cur.0 = a[0] + ox;
                    pb.line_to(cur.0, cur.1);
                }
                'V' => {
                    cur.1 = a[0] + oy;
                    pb.line_to(cur.0, cur.1);
                }
                'C' => {
                    pb.cubic_to(a[0] + ox, a[1] + oy, a[2] + ox, a[3] + oy, a[4] + ox, a[5] + oy);
                    cur = (a[4] + ox, a[5] + oy);
                }
                'Q' => {
                    pb.quad_to(a[0] + ox, a[1] + oy, a[2] + ox, a[3] + oy);
                    cur = (a[2] + ox, a[3] + oy);
                }
                'A' => {
                    let to = (a[5] + ox, a[6] + oy);
                    arc(&mut pb, cur, a[0], a[1], a[2], a[3] != 0.0, a[4] != 0.0, to);
                    cur = to;
                }
                _ => return None,
            }
        }
    }
    pb.finish()
}

pub fn render(text: &str, scale: f64) -> Result<Image, String> {
    let tags = tags(text);
    let root = tags.iter().find(|t| t.name == "svg").ok_or("no <svg> element")?;
    let view: Vec<f32> = root.attr("viewBox").map(numbers).unwrap_or_default();
    let (w, h) = if root.attr("width").is_some() { (root.num("width"), root.num("height")) } else { (view.get(2).copied().unwrap_or(0.0), view.get(3).copied().unwrap_or(0.0)) };
    let (pw, ph) = ((w as f64 * scale).ceil() as u32, (h as f64 * scale).ceil() as u32);
    let mut pixmap = Pixmap::new(pw, ph).ok_or("empty svg")?;
    let (vw, vh) = if view.len() == 4 { (view[2], view[3]) } else { (w, h) };
    let base = Transform::from_scale(pw as f32 / vw, ph as f32 / vh).pre_translate(-view.first().copied().unwrap_or(0.0), -view.get(1).copied().unwrap_or(0.0));
    let mut stack: Vec<(Vec<(String, String)>, Transform)> = Vec::new();
    let inherited = |stack: &Vec<(Vec<(String, String)>, Transform)>, own: &Tag, k: &str| -> Option<String> {
        own.attr(k).map(String::from).or_else(|| stack.iter().rev().find_map(|(a, _)| a.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())))
    };
    for t in &tags {
        if t.closing {
            stack.pop();
            continue;
        }
        if matches!(t.name, "svg" | "g") {
            let own = t.attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            let xf = stack.last().map_or(base, |s| s.1).pre_concat(t.attr("transform").map_or(Transform::identity(), transform));
            if !t.self_closing {
                stack.push((own, if t.name == "svg" { base } else { xf }));
            }
            continue;
        }
        let xf = stack.last().map_or(base, |s| s.1).pre_concat(t.attr("transform").map_or(Transform::identity(), transform));
        let built = match t.name {
            "path" => path(t.attr("d").unwrap_or("")),
            "circle" => PathBuilder::from_circle(t.num("cx"), t.num("cy"), t.num("r")),
            "rect" => {
                let (x, y, rw, rh, rx) = (t.num("x"), t.num("y"), t.num("width"), t.num("height"), t.num("rx"));
                let mut pb = PathBuilder::new();
                if rx > 0.0 {
                    pb.move_to(x + rx, y);
                    pb.line_to(x + rw - rx, y);
                    arc(&mut pb, (x + rw - rx, y), rx, rx, 0.0, false, true, (x + rw, y + rx));
                    pb.line_to(x + rw, y + rh - rx);
                    arc(&mut pb, (x + rw, y + rh - rx), rx, rx, 0.0, false, true, (x + rw - rx, y + rh));
                    pb.line_to(x + rx, y + rh);
                    arc(&mut pb, (x + rx, y + rh), rx, rx, 0.0, false, true, (x, y + rh - rx));
                    pb.line_to(x, y + rx);
                    arc(&mut pb, (x, y + rx), rx, rx, 0.0, false, true, (x + rx, y));
                    pb.close();
                    pb.finish()
                } else {
                    tiny_skia::Rect::from_xywh(x, y, rw, rh).map(PathBuilder::from_rect)
                }
            }
            _ => continue,
        };
        let Some(p) = built else { continue };
        let fill = inherited(&stack, t, "fill").unwrap_or_else(|| "#000000".into());
        if let Some(c) = color(&fill) {
            let mut paint = Paint::default();
            paint.set_color(c);
            paint.anti_alias = true;
            pixmap.fill_path(&p, &paint, FillRule::Winding, xf, None);
        }
        if let Some(c) = inherited(&stack, t, "stroke").as_deref().and_then(color) {
            let mut paint = Paint::default();
            paint.set_color(c);
            paint.anti_alias = true;
            let mut stroke = Stroke { width: inherited(&stack, t, "stroke-width").and_then(|v| v.parse().ok()).unwrap_or(1.0), ..Default::default() };
            stroke.line_cap = if inherited(&stack, t, "stroke-linecap").as_deref() == Some("round") { LineCap::Round } else { LineCap::Butt };
            stroke.line_join = if inherited(&stack, t, "stroke-linejoin").as_deref() == Some("round") { LineJoin::Round } else { LineJoin::Miter };
            pixmap.stroke_path(&p, &paint, &stroke, xf, None);
        }
    }
    let mut data = Vec::with_capacity((pw * ph * 4) as usize);
    for p in pixmap.pixels() {
        let c = p.demultiply();
        data.extend([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(Image { w: pw as usize, h: ph as usize, ch: 4, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filled_rect_covers_its_pixels_and_leaves_the_rest_clear() {
        let img = render(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect x="0" y="0" width="2" height="4" fill="#ff0000"/></svg>"##, 1.0).unwrap();
        assert_eq!((img.w, img.h), (4, 4));
        assert_eq!(&img.data[0..4], &[255, 0, 0, 255]);
        assert_eq!(img.data[3 * 4 + 3], 0);
    }

    #[test]
    fn stroked_path_with_arc_and_relative_moves_draws_something() {
        let img = render(r##"<svg viewBox="0 0 16 16" fill="none" stroke="#fff" stroke-width="2"><path d="M2 8 A6 6 0 0 1 14 8 h-2 v3 z"/></svg>"##, 2.0).unwrap();
        assert_eq!((img.w, img.h), (32, 32));
        assert!(img.data.chunks(4).any(|p| p[3] == 255));
    }

    #[test]
    fn scale_multiplies_the_output_size() {
        let img = render(r##"<svg viewBox="0 0 8 4"></svg>"##, 3.0).unwrap();
        assert_eq!((img.w, img.h), (24, 12));
    }
}

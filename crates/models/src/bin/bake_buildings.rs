//! Bakes a level's `buildings`, `shops` and start lines into <level>.buildings.bin (one triangle mesh each) and tools/levels/buildings_atlas.png.
//! Usage: cargo run -p models --release --bin bake_buildings tools/levels/hafren_5km.json [out_dir]
//! With out_dir, both files go there instead of beside the level and into tools/levels.

use models::buildings::{build, paint_atlas, Size};
use models::prims::Text;
use models::{crops, farms, shops, start_lines};
use models::Mesh;
use serde_json::{json, Value};
use std::path::PathBuf;

/// Header JSON keys copied from a level building, in this order.
const META: [&str; 5] = ["x", "z", "rot", "L", "W"];

fn r3(v: f32) -> f32 {
    ((v as f64 * 1000.0 + 0.5).floor() / 1000.0) as f32
}

fn texts(t: &[Text]) -> Value {
    json!(t.iter().map(|t| json!({ "text": t.text, "color": t.color, "w": t.w, "h": t.h, "p": t.p, "q": t.q })).collect::<Vec<_>>())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let level_path = PathBuf::from(&args[1]);
    let out_dir = args.get(2).map(PathBuf::from);
    let level: Value = serde_json::from_slice(&std::fs::read(&level_path).unwrap()).unwrap();

    let mut entries: Vec<(String, Mesh)> = vec![];
    for b in level["buildings"].as_array().into_iter().flatten() {
        let num = |k: &str| b[k].as_f64();
        let size = Size { l: num("L"), w: num("W"), h: num("h") };
        let mesh = build(b["type"].as_str().unwrap(), b["seed"].as_u64().unwrap() as u32, size).expect("unknown building type");
        let mut head: Vec<String> = META.iter().filter(|k| !b[**k].is_null()).map(|k| format!("\"{k}\":{}", b[*k])).collect();
        head.push(format!("\"h\":{}", if b["h"].is_null() { "0".to_string() } else { b["h"].to_string() }));
        head.push(format!("\"np\":{}", mesh.pos.len()));
        entries.push((format!("{{{}}}", head.join(",")), mesh));
    }

    // Each farmstead is one entry (one draw): its parts stand at their own heights in the mesh, and the header lists their footprints for the colliders.
    for f in level["farms"].as_array().into_iter().flatten() {
        let (fx, fz) = (f["x"].as_f64().unwrap(), f["z"].as_f64().unwrap());
        let list = f["parts"].as_array().cloned().unwrap_or_default();
        let parts: Vec<farms::Part> = list
            .iter()
            .map(|p| farms::Part {
                kind: p["type"].as_str().unwrap().to_string(),
                seed: p["seed"].as_u64().unwrap() as u32,
                x: p["x"].as_f64().unwrap() - fx,
                z: p["z"].as_f64().unwrap() - fz,
                rot: p["rot"].as_f64().unwrap(),
                dy: p["dy"].as_f64().unwrap(),
            })
            .collect();
        let (mesh, tops) = farms::build_farmstead(&parts);
        let feet: Vec<Value> = list.iter().zip(&tops).map(|(p, h)| json!({ "x": p["x"], "z": p["z"], "rot": p["rot"], "L": p["L"], "W": p["W"], "h": h })).collect();
        let head = json!({ "kind": "farm", "x": fx, "z": fz, "parts": feet, "np": mesh.pos.len() });
        entries.push((head.to_string(), mesh));
    }

    // Each crop plot is one entry (one draw) at its polygon's middle, its soil, ridges and plants following the terrain.
    let plots = level["plots"].as_array().cloned().unwrap_or_default();
    if !plots.is_empty() {
        let heights = assets::level_json::decode_height(&level).expect("level heightmap");
        let size = level["size"].as_f64().unwrap_or(600.0);
        let n = (heights.len() as f64).sqrt() as usize;
        let cell = size / (n - 1) as f64;
        let height = |x: f64, z: f64| {
            let (fx, fz) = (((x + size / 2.0) / cell).clamp(0.0, (n - 1) as f64 - 1e-6), ((z + size / 2.0) / cell).clamp(0.0, (n - 1) as f64 - 1e-6));
            let (c, r) = (fx as usize, fz as usize);
            let (u, v) = (fx - c as f64, fz - r as f64);
            let h = |c: usize, r: usize| heights[r * n + c] as f64;
            (h(c, r) * (1.0 - u) + h(c + 1, r) * u) * (1.0 - v) + (h(c, r + 1) * (1.0 - u) + h(c + 1, r + 1) * u) * v
        };
        for (i, p) in plots.iter().enumerate() {
            let pts: Vec<(f64, f64)> = p["pts"].as_array().unwrap().iter().map(|q| (q["x"].as_f64().unwrap(), q["z"].as_f64().unwrap())).collect();
            let (cx, cz) = (pts.iter().map(|q| q.0).sum::<f64>() / pts.len() as f64, pts.iter().map(|q| q.1).sum::<f64>() / pts.len() as f64);
            let mid = height(cx, cz);
            let crop = p["crop"].as_str().unwrap_or(crops::CROPS[0]);
            let rows = p["rows"].as_f64().unwrap_or(0.0);
            let ground = |x: f64, z: f64| height(cx + x, cz + z) - mid;
            let mut mesh = crops::build(crop, i as u32 + 1, &pts, rows, 0, &ground).expect("unknown crop");
            // Coarser levels are appended to the same mesh; the header says which vertices (from, count) and error (metres) each one has.
            let mut lods = vec![];
            for (d, e) in crops::LOD_ERRORS_M.iter().enumerate() {
                let m = crops::build(crop, i as u32 + 1, &pts, rows, d as u8 + 1, &ground).expect("unknown crop");
                lods.push(json!([mesh.pos.len() / 3, m.pos.len() / 3, e]));
                mesh.pos.extend(m.pos);
                mesh.nrm.extend(m.nrm);
                mesh.uv.extend(m.uv);
                mesh.col.extend(m.col);
            }
            let head = json!({ "kind": "plot", "x": (cx * 100.0).round() / 100.0, "z": (cz * 100.0).round() / 100.0, "lods": lods, "np": mesh.pos.len() });
            entries.push((head.to_string(), mesh));
        }
    }

    // Shops (`shops[i].model`) are baked without their ground pad or sign text, which the game draws itself.
    for (i, sh) in level["shops"].as_array().into_iter().flatten().enumerate() {
        let m = &sh["model"];
        let Some(seed) = m["seed"].as_u64() else { continue };
        let d = shops::Options::default();
        let o = shops::Options {
            pal: m["pal"].as_str().map_or(d.pal, str::to_string),
            size: m["size"].as_f64().unwrap_or(d.size),
            sign: m["sign"].as_str().unwrap_or("").to_string(),
            bunting: m["bunting"].as_bool().unwrap_or(d.bunting),
            style: m["style"].as_str().unwrap_or("").to_string(),
            no_pad: true,
        };
        let s = shops::build(seed as u32, &o);
        let head = json!({ "kind": "shop", "shop": i, "x": m["x"], "z": m["z"], "yaw": if m["yaw"].is_null() { json!(0) } else { m["yaw"].clone() }, "box": s.bounds, "texts": texts(&s.texts), "np": s.mesh.pos.len() });
        entries.push((head.to_string(), s.mesh));
    }
    // One start line variant per seed at the origin, cars leaving towards -z; the game places a copy at each rally end.
    if level["rallies"].as_array().is_some_and(|r| !r.is_empty()) {
        for seed in start_lines::SEEDS {
            let s = start_lines::build(seed, &start_lines::Options { width: start_lines::WIDTH, len: start_lines::LEN, ..Default::default() });
            let head = json!({ "kind": "start_line", "seed": seed, "texts": texts(&s.texts), "np": s.mesh.pos.len() });
            entries.push((head.to_string(), s.mesh));
        }
    }

    let head = format!("[{}]", entries.iter().map(|e| e.0.as_str()).collect::<Vec<_>>().join(","));
    let pad = (4 - (4 + head.len()) % 4) % 4;
    let mut out = ((head.len() + pad) as u32).to_le_bytes().to_vec();
    out.extend(head.as_bytes());
    out.extend(std::iter::repeat(b' ').take(pad));
    for (_, m) in &entries {
        for a in [&m.pos, &m.nrm, &m.uv, &m.col] {
            for v in a.iter() {
                out.extend(r3(*v).to_le_bytes());
            }
        }
    }
    let bin_path = match &out_dir {
        Some(d) => d.join(level_path.file_name().unwrap()).with_extension("buildings.bin"),
        None => level_path.with_extension("buildings.bin"),
    };
    let png_path = match &out_dir {
        Some(d) => d.join("buildings_atlas.png"),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/levels/buildings_atlas.png"),
    };
    std::fs::write(&bin_path, out).unwrap();
    let atlas = paint_atlas();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(&png_path).unwrap()), atlas.width as u32, atlas.height as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&atlas.rgba).unwrap();
    println!("{} buildings, {} triangles", entries.len(), entries.iter().map(|e| e.1.tris()).sum::<usize>());
}

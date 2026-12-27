//! Bakes a level's `buildings`, `farms`, `shops` and the spectator figures into <level>.buildings.bin (one triangle mesh each) and tools/levels/buildings_atlas.png.

use models::buildings::{build, open_solids, paint_atlas, Size};
use models::prims::Text;
use models::{farms, shops};
use models::{Mesh, Solid};
use serde_json::{json, Value};
use std::path::PathBuf;

const META: [&str; 5] = ["x", "z", "rot", "L", "W"];

fn r3(v: f32) -> f32 {
    ((v as f64 * 1000.0 + 0.5).floor() / 1000.0) as f32
}

fn texts(t: &[Text]) -> Value {
    json!(t.iter().map(|t| json!({ "text": t.text, "color": t.color, "w": t.w, "h": t.h, "p": t.p, "q": t.q })).collect::<Vec<_>>())
}

fn solids(list: &[Solid]) -> Value {
    json!(list.iter().map(Solid::row).collect::<Vec<_>>())
}

fn check_placed(entry: &Value, keys: &[&str], what: &str) -> Result<(), String> {
    for &k in keys {
        let v = entry[k].as_f64().ok_or_else(|| format!("{what} has no number for {k}"))?;
        if matches!(k, "L" | "W") && v <= 0.0 {
            return Err(format!("{what} needs {k} above 0, not {v}"));
        }
    }
    Ok(())
}

fn or_exit(r: Result<(), String>) {
    if let Err(why) = r {
        eprintln!("bake_buildings: {why}");
        std::process::exit(1);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(level_arg) = args.get(1) else {
        eprintln!("usage: bake_buildings <level.json> [out_dir]");
        std::process::exit(2);
    };
    let level_path = PathBuf::from(level_arg);
    let out_dir = args.get(2).map(PathBuf::from);
    let level: Value = serde_json::from_slice(&std::fs::read(&level_path).unwrap()).unwrap();

    let mut entries: Vec<(String, Mesh)> = vec![];
    for (i, b) in level["buildings"].as_array().into_iter().flatten().enumerate() {
        or_exit(check_placed(b, &META, &format!("buildings[{i}]")));
        let num = |k: &str| b[k].as_f64();
        let size = Size { l: num("L"), w: num("W"), h: num("h") };
        let mesh = build(b["type"].as_str().unwrap(), b["seed"].as_u64().unwrap() as u32, size).unwrap_or_else(|| panic!("unknown building type {}", b["type"])).lit_at_yaw(-num("rot").unwrap_or(0.0));
        let mut head: Vec<String> = META.iter().map(|k| format!("\"{k}\":{}", b[*k])).collect();
        head.push(format!("\"h\":{}", if b["h"].is_null() { "0".to_string() } else { b["h"].to_string() }));
        if let Some(open) = open_solids(b["type"].as_str().unwrap(), num("L").unwrap(), num("W").unwrap()) {
            head.push(format!("\"solids\":{}", solids(&open)));
        }
        head.push(format!("\"np\":{}", mesh.pos.len()));
        entries.push((format!("{{{}}}", head.join(",")), mesh));
    }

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
        let feet: Vec<Value> = list.iter().zip(&tops)
            .map(|(p, h)| {
                let mut foot = json!({ "x": p["x"], "z": p["z"], "rot": p["rot"], "L": p["L"], "W": p["W"], "h": h });
                if let Some(open) = farms::open_solids(p["type"].as_str().unwrap()) {
                    foot["solids"] = solids(&open);
                }
                foot
            })
            .collect();
        let head = json!({ "kind": "farm", "x": fx, "z": fz, "parts": feet, "np": mesh.pos.len() });
        entries.push((head.to_string(), mesh));
    }

    for (i, sh) in level["shops"].as_array().into_iter().flatten().enumerate() {
        let m = &sh["model"];
        let Some(seed) = m["seed"].as_u64() else { continue };
        or_exit(check_placed(m, &["x", "z"], &format!("shops[{i}].model")));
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
        let head = json!({ "kind": "shop", "shop": i, "x": m["x"], "z": m["z"], "yaw": if m["yaw"].is_null() { json!(0) } else { m["yaw"].clone() }, "box": s.bounds, "solids": solids(&s.solids), "fence": solids(&s.fence), "texts": texts(&s.texts), "np": s.mesh.pos.len() });
        entries.push((head.to_string(), s.mesh.lit_at_yaw(m["yaw"].as_f64().unwrap_or(0.0))));
    }

    for m in models::spectators::figures() {
        let (lo, hi) = m.pos.chunks(3).fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
            (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
        });
        let bounds = [lo[0], lo[1], lo[2], hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]].map(r3);
        let head = json!({ "kind": "spectator", "box": bounds, "np": m.pos.len() });
        entries.push((head.to_string(), m));
    }

    let head = format!("[{}]", entries.iter().map(|e| e.0.as_str()).collect::<Vec<_>>().join(","));
    let pad = (4 - (4 + head.len()) % 4) % 4;
    let mut out = ((head.len() + pad) as u32).to_le_bytes().to_vec();
    out.extend(head.as_bytes());
    out.extend(std::iter::repeat(b' ').take(pad));
    for (_, m) in &entries {
        for v in m.pos.iter().chain(&m.nrm) {
            out.extend(r3(*v).to_le_bytes());
        }
        for v in &m.uv {
            out.extend(v.to_le_bytes());
        }
        for v in &m.col {
            out.extend(r3(*v).to_le_bytes());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_building_the_game_could_not_place_is_refused_by_name() {
        let whole = json!({ "x": -1.0, "z": 0, "rot": 0, "L": 8, "W": 6 });
        assert_eq!(check_placed(&whole, &META, "buildings[0]"), Ok(()));
        for (key, bad) in [("x", json!(null)), ("rot", json!("north")), ("L", json!(null)), ("W", json!(0))] {
            let mut b = whole.clone();
            b[key] = bad;
            let why = check_placed(&b, &META, "buildings[7]").unwrap_err();
            assert!(why.contains("buildings[7]") && why.contains(key), "{why}");
        }
    }
}

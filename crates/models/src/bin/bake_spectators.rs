//! Bakes 40 limbless spectators into models/spectators/spectators.glb: 20 random, 20 with umbrellas (one node + mesh each, real metres).

use models::spectators::{scale_root, spectator, Opts};
use models::Mesh;
use serde_json::json;
use std::path::PathBuf;

fn roster() -> Vec<(u32, f64, &'static str)> {
    (0..40)
        .map(|i| {
            let height = 1.35 + 0.6 * ((i as f64 * 0.618_034) % 1.0);
            (i as u32 + 1, height, if i < 20 { "random" } else { "umbrella" })
        })
        .collect()
}

fn glb(people: &[Mesh]) -> Vec<u8> {
    let (mut bin, mut views, mut accessors, mut meshes, mut nodes) = (Vec::<u8>::new(), vec![], vec![], vec![], vec![]);
    let mut push = |arr: &[f32], count: usize, extra: serde_json::Value| {
        views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": arr.len() * 4, "target": 34962 }));
        for v in arr {
            bin.extend(v.to_le_bytes());
        }
        let mut acc = json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": count, "type": "VEC3" });
        acc.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        accessors.push(acc);
        accessors.len() - 1
    };
    for (i, p) in people.iter().enumerate() {
        let n = p.pos.len() / 3;
        let (mut mn, mut mx) = ([1e9f64; 3], [-1e9f64; 3]);
        for v in p.pos.chunks(3) {
            for k in 0..3 {
                mn[k] = mn[k].min(v[k] as f64);
                mx[k] = mx[k].max(v[k] as f64);
            }
        }
        let mut normals = vec![];
        for t in p.pos.chunks(9) {
            let a: Vec<f64> = t.iter().map(|v| *v as f64).collect();
            let (e1, e2) = ([a[3] - a[0], a[4] - a[1], a[5] - a[2]], [a[6] - a[0], a[7] - a[1], a[8] - a[2]]);
            let c = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            let l = if l == 0.0 { 1.0 } else { l };
            for _ in 0..3 {
                normals.extend([(c[0] / l) as f32, (c[1] / l) as f32, (c[2] / l) as f32]);
            }
        }
        let pa = push(&p.pos, n, json!({ "min": mn, "max": mx }));
        let na = push(&normals, n, json!({}));
        let ca = push(&p.col, n, json!({}));
        meshes.push(json!({ "name": format!("Spectator{i}"), "primitives": [{ "attributes": { "POSITION": pa, "NORMAL": na, "COLOR_0": ca }, "material": 0, "mode": 4 }] }));
        nodes.push(json!({ "name": format!("Spectator{i}"), "mesh": i }));
    }
    let doc = json!({
        "asset": { "version": "2.0", "generator": "crates/models bake_spectators" },
        "scene": 0, "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }], "nodes": nodes, "meshes": meshes,
        "materials": [{ "name": "Spectator", "doubleSided": true, "pbrMetallicRoughness": { "baseColorFactor": [1, 1, 1, 1], "metallicFactor": 0, "roughnessFactor": 1 } }],
        "accessors": accessors, "bufferViews": views, "buffers": [{ "byteLength": bin.len() }],
    });
    let mut js = serde_json::to_vec(&doc).unwrap();
    js.resize(js.len().div_ceil(4) * 4, b' ');
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend((12 + 8 + js.len() as u32 + 8 + bin.len() as u32).to_le_bytes());
    out.extend((js.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(js);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

#[cfg(test)]
mod tests {
    use super::roster;

    #[test]
    fn roster_bakes_twenty_random_and_twenty_umbrella_spectators() {
        let r = roster();
        assert_eq!(r.len(), 40);
        assert_eq!(r.iter().filter(|p| p.2 == "random").count(), 20);
        assert_eq!(r.iter().filter(|p| p.2 == "umbrella").count(), 20);
    }
}

fn main() {
    let out_path = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/spectators/spectators.glb"));
    let people: Vec<Mesh> = roster()
        .into_iter()
        .map(|(seed, height, pose)| {
            let opts = Opts { marshals: true, rain: false, pose: pose.into(), hair: "random".into(), jacket: "random".into() };
            let mut m = Mesh::default();
            spectator(&mut m, &scale_root(height / 1.75), seed, &opts);
            println!("Spectator seed {seed} {height} m {} tris", m.tris());
            m
        })
        .collect();
    std::fs::create_dir_all(out_path.parent().unwrap()).unwrap();
    std::fs::write(&out_path, glb(&people)).unwrap();
}

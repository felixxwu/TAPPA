//! Assembles `car.tscn.tapn` from `car.json`: GLB bodies, box and cylinder parts and their placements.

use crate::{
    settings,
    mesh::Surface,
    out::Out,
    scene::{add_model, load, mul, Builder, Mat4, IDENTITY},
};
use serde_json::Value;
use std::{f32::consts::TAU, fs, path::Path};

fn placement(rows: &Value) -> Result<Mat4, String> {
    let v: Vec<f32> = rows.as_array().ok_or("xf is not an array")?.iter().map(|x| x.as_f64().map(|n| n as f32).ok_or("xf has a value that is not a number")).collect::<Result<_, _>>()?;
    if v.len() != 12 {
        return Err("xf needs 12 numbers".into());
    }
    let mut m = [0.0; 12];
    for r in 0..3 {
        for c in 0..3 {
            m[c * 3 + r] = v[r * 3 + c];
        }
    }
    m[9..].copy_from_slice(&v[9..]);
    Ok(m)
}

fn chain(node: &Value) -> Result<Mat4, String> {
    node["xf"].as_array().into_iter().flatten().try_fold(IDENTITY, |acc, x| Ok(mul(&acc, &placement(x)?)))
}

pub fn box_surface(size: [f32; 3]) -> Surface {
    let mut s = Surface::default();
    let start = [size[0] * -0.5, size[1] * -0.5, size[2] * -0.5];
    let point = |s: &mut Surface, p: [f32; 3], n: [f32; 3], t: [f32; 3], uv: [f32; 2]| {
        s.vertex.push(p);
        s.normal.push(n);
        s.tangent.push([t[0], t[1], t[2], 1.0]);
        s.uv.push(uv);
    };
    let (third, two_thirds) = (1.0f32 / 3.0, 2.0f32 / 3.0);
    let quads = |s: &mut Surface, i2: u32, this: u32, prev: u32| {
        for k in 0..2 {
            let (a, b, c, d) = (prev + i2 - 2 + k, prev + i2 + k, this + i2 - 2 + k, this + i2 + k);
            s.index.extend([a, b, c, b, d, c]);
        }
    };
    let (mut this, mut prev) = (0u32, 0u32);
    let mut y = start[1];
    for j in 0..=1u32 {
        let mut x = start[0];
        for i in 0..=1u32 {
            let (u, v) = (i as f32 / 3.0, j as f32 / 2.0);
            point(&mut s, [x, -y, -start[2]], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [u, v]);
            point(&mut s, [-x, -y, start[2]], [0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [two_thirds + u, v]);
            if i > 0 && j > 0 {
                quads(&mut s, i * 2, this, prev);
            }
            x += size[0];
        }
        y += size[1];
        prev = this;
        this = s.vertex.len() as u32;
    }
    y = start[1];
    prev = 0;
    this = s.vertex.len() as u32;
    for j in 0..=1u32 {
        let mut z = start[2];
        for i in 0..=1u32 {
            let (u, v) = (i as f32 / 3.0, j as f32 / 2.0);
            point(&mut s, [-start[0], -y, -z], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [third + u, v]);
            point(&mut s, [start[0], -y, z], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [u, 0.5 + v]);
            if i > 0 && j > 0 {
                quads(&mut s, i * 2, this, prev);
            }
            z += size[2];
        }
        y += size[1];
        prev = this;
        this = s.vertex.len() as u32;
    }
    let mut z = start[2];
    prev = 0;
    this = s.vertex.len() as u32;
    for j in 0..=1u32 {
        let mut x = start[0];
        for i in 0..=1u32 {
            let (u, v) = (i as f32 / 3.0, j as f32 / 2.0);
            point(&mut s, [-x, -start[1], -z], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [third + u, 0.5 + v]);
            point(&mut s, [x, start[1], -z], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [two_thirds + u, 0.5 + v]);
            if i > 0 && j > 0 {
                quads(&mut s, i * 2, this, prev);
            }
            x += size[0];
        }
        z += size[2];
        prev = this;
        this = s.vertex.len() as u32;
    }
    s
}

pub fn cylinder_surface(top: f32, bottom: f32, height: f32) -> Surface {
    const SEGMENTS: u32 = 64;
    const RINGS: u32 = 4;
    let mut s = Surface::default();
    let add = |s: &mut Surface, p: [f32; 3], n: [f32; 3], t: [f32; 3], uv: [f32; 2]| {
        s.vertex.push(p);
        s.normal.push(n);
        s.tangent.push([t[0], t[1], t[2], 1.0]);
        s.uv.push(uv);
    };
    let side_y = (bottom - top) / height;
    let (mut this, mut prev) = (0u32, 0u32);
    for j in 0..=RINGS + 1 {
        let v = j as f32 / (RINGS + 1) as f32;
        let radius = top + (bottom - top) * v;
        let y = height * 0.5 - height * v;
        for i in 0..=SEGMENTS {
            let u = i as f32 / SEGMENTS as f32;
            let (x, z) = ((u * TAU).sin(), (u * TAU).cos());
            let n = crate::mesh::normalized([x, side_y, z]);
            add(&mut s, [x * radius, y, z * radius], n, [z, 0.0, -x], [u, v * 0.5]);
            if i > 0 && j > 0 {
                s.index.extend([prev + i - 1, prev + i, this + i - 1, prev + i, this + i, this + i - 1]);
            }
        }
        prev = this;
        this = s.vertex.len() as u32;
    }
    for (radius, y, normal, centre_uv, flip) in [(top, height * 0.5, 1.0f32, [0.25f32, 0.75f32], false), (bottom, height * -0.5, -1.0, [0.75, 0.75], true)] {
        let centre = s.vertex.len() as u32;
        add(&mut s, [0.0, y, 0.0], [0.0, normal, 0.0], [1.0, 0.0, 0.0], centre_uv);
        for i in 0..=SEGMENTS {
            let r = i as f32 / SEGMENTS as f32;
            let (x, z) = ((r * TAU).sin(), (r * TAU).cos());
            let uv = if flip { [0.5 + (x + 1.0) * 0.25, 1.0 - (z + 1.0) * 0.25] } else { [(x + 1.0) * 0.25, 0.5 + (z + 1.0) * 0.25] };
            add(&mut s, [x * radius, y, z * radius], [0.0, normal, 0.0], [1.0, 0.0, 0.0], uv);
            if i > 0 {
                let at = s.vertex.len() as u32;
                s.index.extend(if flip { [centre, at - 2, at - 1] } else { [centre, at - 1, at - 2] });
            }
        }
    }
    s
}

fn primitive(node: &Value) -> Result<Surface, String> {
    if let Some(size) = node.get("box") {
        let f = |k: usize| size.get(k).and_then(Value::as_f64).map(|n| n as f32).ok_or("box needs 3 numbers");
        return Ok(box_surface([f(0)?, f(1)?, f(2)?]));
    }
    let c = node.get("cylinder").ok_or("node has no glb, box or cylinder")?;
    let f = |k: &str| c[k].as_f64().map(|n| n as f32).ok_or(format!("cylinder {k} is not a number"));
    let height = f("height")?;
    if height <= 0.0 {
        return Err("cylinder height must be above 0".into());
    }
    Ok(cylinder_surface(f("top_radius")?, f("bottom_radius")?, height))
}

pub fn import(root: &Path, out: &mut Out) -> Result<(), String> {
    let doc: Value = serde_json::from_slice(&fs::read(root.join("car.json")).map_err(|e| format!("car.json: {e}"))?).map_err(|e| format!("car.json: {e}"))?;
    let mut b = Builder::default();
    let (mut materials, mut material_ids, mut mesh_ids) = (std::collections::HashMap::new(), std::collections::HashMap::new(), std::collections::HashMap::new());
    for (name, def) in doc["materials"].as_object().ok_or("car.json has no materials")? {
        let value = match def.as_str() {
            Some(file) => serde_json::from_slice::<Value>(&fs::read(root.join(file)).map_err(|e| format!("{file}: {e}"))?).map_err(|e| format!("{file}: {e}"))?["resource"].clone(),
            None => def.clone(),
        };
        materials.insert(name.clone(), value);
    }
    for node in doc["nodes"].as_array().ok_or("car.json has no nodes")? {
        let path = node["path"].as_str().ok_or("node without path")?;
        let visible = node["visible"].as_bool().unwrap_or(true);
        let xf = chain(node)?;
        if let Some(glb) = node["glb"].as_str() {
            let src = root.join(glb);
            let dir = Path::new(glb).parent().unwrap().to_string_lossy().to_string();
            let lods = settings::of(root, glb).bool("meshes/generate_lods").unwrap_or(true);
            add_model(&mut b, &load(&src, &format!("res://{dir}"))?, lods, &format!("{path}/"), &xf, visible);
            continue;
        }
        let surface = primitive(node).map_err(|e| format!("car.json: {path}: {e}"))?;
        let material = materials.get(node["material"].as_str().unwrap_or("")).ok_or("node names an unknown material")?.clone();
        let name = node["material"].as_str().unwrap_or("").to_string();
        let id = *material_ids.entry(name).or_insert_with(|| b.material(material));
        let key = format!("{}{}", node["box"], node["cylinder"]);
        let m = *mesh_ids.entry(key).or_insert_with(|| b.mesh(&[(surface, -1)], false));
        b.node(path, &xf, m, &[id], visible);
    }
    let (header, sections) = b.finish();
    out.tapn("res://car.tscn", "scene", header, sections).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_has_four_vertices_per_face_and_two_triangles() {
        let b = box_surface([1.0, 2.0, 3.0]);
        assert_eq!((b.vertex.len(), b.index.len()), (24, 36));
        assert!(b.index.iter().all(|&i| (i as usize) < b.vertex.len()));
    }

    #[test]
    fn a_cylinder_indexes_only_its_own_vertices() {
        let c = cylinder_surface(0.5, 0.5, 1.0);
        assert!(c.index.len() % 3 == 0 && c.index.iter().all(|&i| (i as usize) < c.vertex.len()));
    }

    #[test]
    fn placement_rows_become_columns() {
        let m = placement(&serde_json::json!([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])).unwrap();
        assert_eq!(m, [1.0, 4.0, 7.0, 2.0, 5.0, 8.0, 3.0, 6.0, 9.0, 10.0, 11.0, 12.0]);
        assert!(placement(&serde_json::json!([1, 2])).is_err());
    }

    #[test]
    fn a_placement_entry_that_is_not_a_number_is_an_error() {
        assert!(placement(&serde_json::json!([1, 0, 0, 0, 1, 0, 0, 0, 1, "0", 0, 0])).is_err());
    }

    #[test]
    fn a_part_with_a_missing_or_malformed_shape_is_an_error() {
        use serde_json::json;
        assert!(primitive(&json!({"box": [1, 2, 3]})).is_ok());
        assert!(primitive(&json!({"cylinder": {"top_radius": 0, "bottom_radius": 1, "height": 1}})).is_ok());
        for bad in [
            json!({"cylindr": {"top_radius": 1, "bottom_radius": 1, "height": 1}}),
            json!({"box": [1, 2]}),
            json!({"box": [1, "2", 3]}),
            json!({"cylinder": {"radius": 1, "height": 1}}),
            json!({"cylinder": {"top_radius": 1, "bottom_radius": 1, "height": 0}}),
        ] {
            assert!(primitive(&bad).is_err(), "{bad}");
        }
    }
}

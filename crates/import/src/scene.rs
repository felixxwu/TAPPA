//! Builds scene `.tapn` files: a `Builder` that collects meshes, materials and node placements, and the glTF/GLB loader that feeds it.

use crate::{settings::Settings, mesh::Surface, out::Section};
use gltf::{buffer::Source, Gltf};
use serde_json::{json, Map, Value};
use std::{fs, path::Path};

pub type Mat4 = [f32; 12];

pub const IDENTITY: Mat4 = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// Godot's Transform3D product: columns of the basis then the origin.
pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let row = |m: &Mat4, r: usize| [m[r], m[3 + r], m[6 + r]];
    let mut out = [0.0; 12];
    for c in 0..3 {
        for r in 0..3 {
            let ar = row(a, r);
            out[c * 3 + r] = ar[0] * b[c * 3] + ar[1] * b[c * 3 + 1] + ar[2] * b[c * 3 + 2];
        }
    }
    for r in 0..3 {
        let ar = row(a, r);
        out[9 + r] = ar[0] * b[9] + ar[1] * b[10] + ar[2] * b[11] + a[9 + r];
    }
    out
}

pub fn from_trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> Mat4 {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let k = 2.0 / (x * x + y * y + z * z + w * w);
    let (xs, ys, zs) = (x * k, y * k, z * k);
    let (wx, wy, wz) = (w * xs, w * ys, w * zs);
    let (xx, xy, xz) = (x * xs, x * ys, x * zs);
    let (yy, yz, zz) = (y * ys, y * zs, z * zs);
    let r = [[1.0 - (yy + zz), xy - wz, xz + wy], [xy + wz, 1.0 - (xx + zz), yz - wx], [xz - wy, yz + wx, 1.0 - (xx + yy)]];
    let mut out = [0.0; 12];
    for c in 0..3 {
        for row in 0..3 {
            out[c * 3 + row] = r[row][c] * s[c];
        }
    }
    out[9..].copy_from_slice(&t);
    out
}

#[derive(Default)]
pub struct Builder {
    meshes: Vec<Value>,
    materials: Vec<Value>,
    nodes: Vec<Value>,
    sections: Vec<Section>,
}

fn bytes_f32(v: impl Iterator<Item = f32>) -> Vec<u8> {
    v.flat_map(f32::to_le_bytes).collect()
}

fn bytes_i32(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|&i| (i as i32).to_le_bytes()).collect()
}

impl Builder {
    pub fn material(&mut self, dump: Value) -> i64 {
        self.materials.push(dump);
        self.materials.len() as i64 - 1
    }

    /// Adds a mesh of surfaces (each with its material index, -1 for none) and generates its LODs.
    pub fn mesh(&mut self, surfaces: &[(Surface, i64)], lods: bool) -> usize {
        let m = self.meshes.len();
        let mut out = Vec::new();
        for (j, (source, material)) in surfaces.iter().enumerate() {
            let mut s = source.clone();
            let mut lod = if lods { s.lods(20.0) } else { vec![] };
            if lods {
                s.optimize(&mut lod);
            }
            let s = &s;
            let mut present: Vec<&str> = Vec::new();
            let mut add = |name: &'static str, data: Vec<u8>, kind: &'static str| {
                present.push(name);
                self.sections.push(Section::new(format!("m{m}.s{j}.{name}"), kind, data));
            };
            add("vertex", bytes_f32(s.vertex.iter().flatten().copied()), "f32");
            if !s.normal.is_empty() {
                add("normal", bytes_f32(s.normal.iter().flatten().copied()), "f32");
            }
            if !s.tangent.is_empty() {
                add("tangent", bytes_f32(s.tangent.iter().flatten().copied()), "f32");
            }
            if !s.color.is_empty() {
                add("color", bytes_f32(s.color.iter().flatten().copied()), "f32");
            }
            if !s.uv.is_empty() {
                add("uv", bytes_f32(s.uv.iter().flatten().copied()), "f32");
            }
            if !s.uv2.is_empty() {
                add("uv2", bytes_f32(s.uv2.iter().flatten().copied()), "f32");
            }
            add("index", bytes_i32(&s.index), "i32");
            for (k, l) in lod.iter().enumerate() {
                self.sections.push(Section::new(format!("m{m}.s{j}.lod{k}"), "i32", bytes_i32(&l.index)));
            }
            let edges: Vec<f64> = lod.iter().map(|l| l.edge_length as f64).collect();
            let aabb: Vec<f64> = s.aabb().iter().map(|&f| f as f64).collect();
            out.push(json!({"primitive": 3, "arrays": present, "lods": edges, "aabb": aabb, "vertex_count": s.vertex.len(), "material": material}));
        }
        self.meshes.push(json!({"surfaces": out}));
        m
    }

    pub fn node(&mut self, path: &str, xf: &Mat4, mesh: usize, materials: &[i64], visible: bool) {
        let flat: Vec<f64> = xf.iter().map(|&f| f as f64).collect();
        self.nodes.push(json!({"path": path, "transform": flat, "mesh": mesh, "materials": materials, "visible": visible}));
    }

    pub fn finish(self) -> (Map<String, Value>, Vec<Section>) {
        let mut h = Map::new();
        h.insert("nodes".into(), self.nodes.into());
        h.insert("meshes".into(), self.meshes.into());
        h.insert("materials".into(), self.materials.into());
        (h, self.sections)
    }
}

pub fn standard_material(name: &str, color: [f32; 4], texture: Option<&str>, double_sided: bool, vertex_color: bool, transparency: i64, metallic: f32, roughness: f32) -> Value {
    json!({
        "class": "StandardMaterial3D", "resource_name": name,
        "albedo_color": color.iter().map(|&c| c as f64).collect::<Vec<_>>(),
        "albedo_texture": texture.unwrap_or("null"),
        "cull_mode": if double_sided { 2 } else { 0 }, "transparency": transparency,
        "metallic": metallic as f64, "roughness": roughness as f64,
        "vertex_color_use_as_albedo": vertex_color, "shading_mode": 1, "texture_filter": 3,
    })
}

fn srgb(c: [f32; 4]) -> [f32; 4] {
    let f = |v: f32| if v < 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}

fn node_name(name: &str) -> String {
    name.chars().map(|c| if ".:@/\"%".contains(c) { '_' } else { c }).collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A glTF file read into surfaces and its node tree, ready to place into a `Builder`.
pub struct Model {
    pub meshes: Vec<Vec<(Surface, Option<usize>)>>,
    pub materials: Vec<Value>,
    pub nodes: Vec<(String, Mat4, usize)>,
}

pub fn load(src: &Path, res_dir: &str) -> Result<Model, String> {
    let bytes = fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let Gltf { document, blob } = Gltf::from_slice(&bytes).map_err(|e| e.to_string())?;
    let base = src.parent().unwrap();
    let stem = src.file_stem().unwrap().to_string_lossy().to_string();
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    for b in document.buffers() {
        buffers.push(match b.source() {
            Source::Bin => blob.clone().ok_or("missing GLB binary chunk")?,
            Source::Uri(u) => fs::read(base.join(percent_decode(u))).map_err(|e| format!("{u}: {e}"))?,
        });
    }
    let image_path = |img: gltf::Image| -> String {
        match img.source() {
            gltf::image::Source::Uri { uri, .. } => {
                let name = percent_decode(uri);
                if base.join(&name).exists() { format!("{res_dir}/{name}") } else { String::new() }
            }
            gltf::image::Source::View { mime_type, .. } => {
                let ext = if mime_type.contains("jpeg") { "jpg" } else { "png" };
                format!("{res_dir}/{stem}_{}.{ext}", img.name().map(str::to_string).unwrap_or_else(|| img.index().to_string()))
            }
        }
    };
    let mut model = Model { meshes: vec![], materials: vec![], nodes: vec![] };
    for mat in document.materials() {
        let pbr = mat.pbr_metallic_roughness();
        let tex = pbr.base_color_texture().map(|t| image_path(t.texture().source())).filter(|p| !p.is_empty());
        let transparency = match mat.alpha_mode() {
            gltf::material::AlphaMode::Opaque => 0,
            gltf::material::AlphaMode::Mask => 2,
            gltf::material::AlphaMode::Blend => 1,
        };
        model.materials.push(standard_material(mat.name().unwrap_or(""), srgb(pbr.base_color_factor()), tex.as_deref(), mat.double_sided(), false, transparency, pbr.metallic_factor(), pbr.roughness_factor()));
    }
    for mesh in document.meshes() {
        let mut surfaces = Vec::new();
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                return Err(format!("mesh {}: only triangle lists are supported", mesh.index()));
            }
            let r = prim.reader(|b| buffers.get(b.index()).map(|v| v.as_slice()));
            let pos: Vec<[f32; 3]> = r.read_positions().ok_or("primitive without positions")?.collect();
            let mut raw = Surface { vertex: pos, ..Default::default() };
            if let Some(n) = r.read_normals() {
                raw.normal = n.collect();
            }
            if let Some(t) = r.read_tangents() {
                raw.tangent = t.collect();
            }
            if let Some(c) = r.read_colors(0) {
                raw.color = c.into_rgba_f32().collect();
            }
            if let Some(u) = r.read_tex_coords(0) {
                raw.uv = u.into_f32().collect();
            }
            if let Some(u) = r.read_tex_coords(1) {
                raw.uv2 = u.into_f32().collect();
            }
            let mut s = compact(raw, r.read_indices().map(|i| i.into_u32().collect()))?;
            s.ensure_tangents();
            let m = prim.material().index();
            if !s.color.is_empty() {
                if let Some(m) = m {
                    model.materials[m]["vertex_color_use_as_albedo"] = true.into();
                }
            }
            surfaces.push((s, m));
        }
        model.meshes.push(surfaces);
    }
    for scene in document.scenes().take(1) {
        let mut stack: Vec<(gltf::Node, String, Mat4)> = scene.nodes().collect::<Vec<_>>().into_iter().rev().map(|n| (n, String::new(), IDENTITY)).collect();
        while let Some((n, parent, parent_xf)) = stack.pop() {
            let local = match n.transform() {
                gltf::scene::Transform::Matrix { matrix } => {
                    let mut m = [0.0; 12];
                    for c in 0..3 {
                        m[c * 3..c * 3 + 3].copy_from_slice(&matrix[c][..3]);
                    }
                    m[9..].copy_from_slice(&matrix[3][..3]);
                    m
                }
                gltf::scene::Transform::Decomposed { translation, rotation, scale } => from_trs(translation, rotation, scale),
            };
            let xf = mul(&parent_xf, &local);
            let name = node_name(n.name().unwrap_or("Node"));
            let path = if parent.is_empty() { name } else { format!("{parent}/{name}") };
            if let Some(mesh) = n.mesh() {
                model.nodes.push((path.clone(), xf, mesh.index()));
            }
            for c in n.children().collect::<Vec<_>>().into_iter().rev() {
                stack.push((c, path.clone(), xf));
            }
        }
    }
    Ok(model)
}

/// Godot drops vertices no triangle uses and flips each triangle's winding.
fn compact(raw: Surface, indices: Option<Vec<u32>>) -> Result<Surface, String> {
    let n = raw.vertex.len();
    let Some(mut idx) = indices else {
        let mut s = raw;
        s.index = (0..n as u32 / 3).flat_map(|f| [f * 3, f * 3 + 2, f * 3 + 1]).collect();
        return Ok(s);
    };
    if idx.len() % 3 != 0 {
        return Err("index count is not a multiple of 3".into());
    }
    for t in idx.chunks_mut(3) {
        t.swap(1, 2);
    }
    let mut used = vec![false; n];
    for &i in &idx {
        *used.get_mut(i as usize).ok_or("index out of range")? = true;
    }
    let mut rev = vec![0u32; n];
    let keep: Vec<usize> = (0..n).filter(|&i| used[i]).collect();
    for (new, &old) in keep.iter().enumerate() {
        rev[old] = new as u32;
    }
    fn pick<T: Copy>(v: &[T], keep: &[usize]) -> Vec<T> {
        if v.is_empty() { vec![] } else { keep.iter().map(|&i| v[i]).collect() }
    }
    Ok(Surface {
        vertex: pick(&raw.vertex, &keep),
        normal: pick(&raw.normal, &keep),
        tangent: pick(&raw.tangent, &keep),
        color: pick(&raw.color, &keep),
        uv: pick(&raw.uv, &keep),
        uv2: pick(&raw.uv2, &keep),
        index: idx.iter().map(|&i| rev[i as usize]).collect(),
    })
}

/// Places every mesh node of `model` into `b` under `prefix` and `base`, sharing meshes and materials within the model.
pub fn add_model(b: &mut Builder, model: &Model, lods: bool, prefix: &str, base: &Mat4, visible: bool) {
    let mut material_ids = vec![None; model.materials.len()];
    let mut mesh_ids = vec![None; model.meshes.len()];
    for (path, xf, mesh) in &model.nodes {
        if mesh_ids[*mesh].is_none() {
            let surfaces: Vec<(Surface, i64)> = model.meshes[*mesh].iter().map(|(s, m)| {
                let id = m.map_or(-1, |m| *material_ids[m].get_or_insert_with(|| b.material(model.materials[m].clone())));
                (s.clone(), id)
            }).collect();
            mesh_ids[*mesh] = Some((b.mesh(&surfaces, lods), surfaces.iter().map(|s| s.1).collect::<Vec<_>>()));
        }
        let (m, mats) = mesh_ids[*mesh].as_ref().unwrap();
        b.node(&format!("{prefix}{path}"), &mul(base, xf), *m, mats, visible);
    }
}

/// Imports one GLB/glTF into the neutral scene header and sections.
pub fn import(src: &Path, root: &Path, opts: &Settings) -> Result<(Map<String, Value>, Vec<Section>), String> {
    let rel = src.parent().unwrap().strip_prefix(root).unwrap().to_string_lossy().to_string();
    let model = load(src, &format!("res://{rel}"))?;
    let mut b = Builder::default();
    add_model(&mut b, &model, opts.bool("meshes/generate_lods").unwrap_or(true), "", &IDENTITY, true);
    Ok(b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_neutral_and_translations_add() {
        let t = from_trs([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
        assert_eq!(mul(&IDENTITY, &t), t);
        assert_eq!(mul(&t, &IDENTITY), t);
        assert_eq!(&mul(&t, &t)[9..], &[2.0, 4.0, 6.0]);
    }

    #[test]
    fn names_lose_characters_godot_forbids_in_node_names() {
        assert_eq!(node_name("a.b:c@d/e\"f%g"), "a_b_c_d_e_f_g");
    }

    #[test]
    fn percent_escapes_decode_and_stray_percents_stay() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn srgb_fixes_black_and_white_and_brightens_midtones() {
        let c = srgb([0.0, 1.0, 0.5, 0.25]);
        assert_eq!(c[0], 0.0);
        assert!((c[1] - 1.0).abs() < 1e-6);
        assert!(srgb([0.2, 0.2, 0.2, 1.0])[0] > 0.2);
        assert_eq!(srgb([0.2, 0.2, 0.2, 0.25])[3], 0.25);
    }
}

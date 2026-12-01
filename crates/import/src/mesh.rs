//! One triangle surface as Godot's glTF importer leaves it: compacted vertices, mikktspace tangents, and distance LODs from the simplifier.

use std::collections::HashMap;

pub type V3 = [f32; 3];

#[derive(Clone, Default)]
pub struct Surface {
    pub vertex: Vec<V3>,
    pub normal: Vec<V3>,
    pub tangent: Vec<[f32; 4]>,
    pub color: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    pub uv2: Vec<[f32; 2]>,
    pub index: Vec<u32>,
}

pub struct Lod {
    pub edge_length: f32,
    pub index: Vec<u32>,
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn normalized(a: V3) -> V3 {
    let l = dot(a, a);
    if l == 0.0 {
        return a;
    }
    let l = l.sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

impl Surface {
    pub fn aabb(&self) -> [f32; 6] {
        let mut lo = self.vertex[0];
        let mut hi = lo;
        for v in &self.vertex {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        [lo[0], lo[1], lo[2], (hi[0] - lo[0]).max(1e-5), (hi[1] - lo[1]).max(1e-5), (hi[2] - lo[2]).max(1e-5)]
    }

    /// Tangents Godot makes when the file has none: mikktspace with UVs, an arbitrary perpendicular without.
    pub fn ensure_tangents(&mut self) {
        if !self.tangent.is_empty() || self.normal.is_empty() {
            return;
        }
        if self.uv.is_empty() {
            self.tangent = self.normal.iter().map(|&n| {
                let t = normalized(cross([n[2], -n[0], n[1]], normalized(n)));
                [t[0], t[1], t[2], 1.0]
            }).collect();
            return;
        }
        let n = self.vertex.len();
        let mut gen = Gen { s: self, tangent: vec![[0.0; 3]; n], binormal: vec![[0.0; 3]; n] };
        mikktspace::generate_tangents(&mut gen);
        let (tan, bin) = (gen.tangent, gen.binormal);
        self.tangent = (0..n).map(|i| {
            // Godot packs the tangent into 16 bits, and a zero one (degenerate UVs) comes back as straight down -Z.
            let tan_i = if dot(tan[i], tan[i]) > 0.0 { tan[i] } else { [0.0, 0.0, -1.0] };
            let d = dot(bin[i], cross(self.normal[i], tan[i]));
            [tan_i[0], tan_i[1], tan_i[2], if d < 0.0 { -1.0 } else { 1.0 }]
        }).collect();
    }

    /// Godot's ImporterMesh::optimize_indices: vertex-cache order for every index buffer, then vertices renumbered by first use coarse to fine.
    pub fn optimize(&mut self, lods: &mut [Lod]) {
        let n = self.vertex.len();
        if self.index.is_empty() {
            return;
        }
        self.index = meshopt::optimize_vertex_cache(&self.index, n);
        for l in lods.iter_mut() {
            l.index = meshopt::optimize_vertex_cache(&l.index, n);
        }
        let merged: Vec<u32> = lods.iter().rev().flat_map(|l| l.index.iter().copied()).chain(self.index.iter().copied()).collect();
        let remap = meshopt::optimize_vertex_fetch_remap(&merged, n);
        apply(&mut self.vertex, &remap);
        apply(&mut self.normal, &remap);
        apply(&mut self.tangent, &remap);
        apply(&mut self.color, &remap);
        apply(&mut self.uv, &remap);
        apply(&mut self.uv2, &remap);
        for i in self.index.iter_mut().chain(lods.iter_mut().flat_map(|l| l.index.iter_mut())) {
            *i = remap[*i as usize];
        }
    }

    /// Godot's ImporterMesh::generate_lods: halve the triangle count until the error budget or the stall limit is hit.
    pub fn lods(&self, normal_merge_angle: f32) -> Vec<Lod> {
        let n = self.vertex.len();
        if self.index.is_empty() || self.index.len() % 3 != 0 || n == 0 {
            return vec![];
        }
        let normals: Vec<V3> = if self.normal.is_empty() {
            let mut out = vec![[0.0; 3]; n];
            for t in self.index.chunks(3) {
                let (v0, v1, v2) = (self.vertex[t[0] as usize], self.vertex[t[1] as usize], self.vertex[t[2] as usize]);
                let nn = normalized(cross(sub(v0, v2), sub(v0, v1)));
                for &i in t {
                    out[i as usize] = nn;
                }
            }
            out
        } else {
            self.normal.clone()
        };
        let threshold = (normal_merge_angle * (std::f32::consts::PI / 180.0)).cos();
        let key = |v: V3| [(v[0] + 0.0).to_bits(), (v[1] + 0.0).to_bits(), (v[2] + 0.0).to_bits()];
        let close2 = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]) < 1e-10;
        let approx = |a: f32, b: f32| a == b || (a - b).abs() < (1e-5f32 * a.abs()).max(1e-5);
        let mut unique: HashMap<[u32; 3], Vec<(usize, usize)>> = HashMap::new();
        let (mut remap, mut inverse) = (Vec::with_capacity(n), Vec::new());
        let (mut merged, mut merged_normals, mut counts) = (Vec::<V3>::new(), Vec::<V3>::new(), Vec::<f32>::new());
        for j in 0..n {
            let (v, nn) = (self.vertex[j], normals[j]);
            let mut found = None;
            if let Some(list) = unique.get(&key(v)) {
                for &(m, o) in list {
                    let ok = (self.uv.is_empty() || close2(self.uv[j], self.uv[o]))
                        && (self.uv2.is_empty() || close2(self.uv2[j], self.uv2[o]))
                        && (self.tangent.is_empty() || (self.tangent[j][3] < 0.0) == (self.tangent[o][3] < 0.0))
                        && dot(normals[o], nn) > threshold
                        && (self.color.is_empty() || (0..4).all(|k| approx(self.color[j][k], self.color[o][k])));
                    if ok {
                        found = Some((m, o));
                        break;
                    }
                }
            }
            match found {
                Some((m, o)) => {
                    remap.push(m);
                    for k in 0..3 {
                        merged_normals[m][k] += normals[o][k];
                    }
                    counts[m] += 1.0;
                }
                None => {
                    let m = merged.len();
                    unique.entry(key(v)).or_default().push((m, j));
                    inverse.push(j);
                    merged.push(v);
                    remap.push(m);
                    merged_normals.push(nn);
                    counts.push(1.0);
                }
            }
        }
        let mut current: Vec<u32> = self.index.iter().map(|&i| remap[i as usize] as u32).collect();
        let mut attribs = vec![0f32; merged.len() * 6];
        for (j, nn) in merged_normals.iter().enumerate() {
            for k in 0..3 {
                attribs[j * 6 + k] = nn[k] / counts[j];
            }
            if !self.color.is_empty() {
                let c = self.color[inverse[j]];
                attribs[j * 6 + 3..j * 6 + 6].copy_from_slice(&c[..3]);
            }
        }
        let mut weights = [1.0f32, 1.0, 1.0, 0.0, 0.0, 0.0];
        if !self.color.is_empty() {
            weights[3..].fill(1.0);
        }
        let scale = meshopt::simplify_scale_decoder(&merged);
        let locks = vec![false; merged.len()];
        let (mut out, mut error, mut allow_prune) = (Vec::new(), 0.0f32, true);
        while current.len() > 24 {
            let count = current.len();
            let target = (((count / 3) / 2) * 3).max(12);
            let mut options = meshopt::SimplifyOptions::Sparse | meshopt::SimplifyOptions::LockBorder;
            if allow_prune {
                options |= meshopt::SimplifyOptions::Prune;
            }
            let mut step = 0.0f32;
            let next = meshopt::simplify_with_attributes_and_locks_decoder(&current, &merged, &attribs, &weights, 24, &locks, target, 1.0, options, Some(&mut step));
            if next.is_empty() && allow_prune {
                allow_prune = false;
                continue;
            }
            error = (error * 1.5).max(step);
            let stalled = next.is_empty() || next.len() as f32 >= count as f32 * 0.75;
            current = next;
            if stalled || error > 1.0 {
                break;
            }
            out.push(Lod { edge_length: (error * scale).max(1e-10), index: current.iter().map(|&i| inverse[i as usize] as u32).collect() });
        }
        out.sort_by(|a, b| a.edge_length.total_cmp(&b.edge_length));
        out
    }
}

fn apply<T: Clone>(v: &mut Vec<T>, remap: &[u32]) {
    if v.is_empty() {
        return;
    }
    let count = remap.iter().filter(|&&r| r != u32::MAX).count();
    let mut new = vec![v[0].clone(); count];
    for (i, x) in v.iter().enumerate() {
        if remap[i] != u32::MAX {
            new[remap[i] as usize] = x.clone();
        }
    }
    *v = new;
}

struct Gen<'a> {
    s: &'a Surface,
    tangent: Vec<V3>,
    binormal: Vec<V3>,
}

impl Gen<'_> {
    fn at(&self, f: usize, v: usize) -> usize {
        self.s.index[f * 3 + v] as usize
    }
}

impl mikktspace::Geometry for Gen<'_> {
    fn num_faces(&self) -> usize {
        self.s.index.len() / 3
    }
    fn num_vertices_of_face(&self, _: usize) -> usize {
        3
    }
    fn position(&self, f: usize, v: usize) -> [f32; 3] {
        self.s.vertex[self.at(f, v)]
    }
    fn normal(&self, f: usize, v: usize) -> [f32; 3] {
        self.s.normal[self.at(f, v)]
    }
    fn tex_coord(&self, f: usize, v: usize) -> [f32; 2] {
        self.s.uv[self.at(f, v)]
    }
    fn set_tangent(&mut self, tangent: [f32; 3], bitangent: [f32; 3], _: f32, _: f32, _: bool, f: usize, v: usize) {
        let i = self.at(f, v);
        self.tangent[i] = tangent;
        self.binormal[i] = [-bitangent[0], -bitangent[1], -bitangent[2]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(n: usize) -> Surface {
        let mut s = Surface::default();
        for y in 0..=n {
            for x in 0..=n {
                s.vertex.push([x as f32, y as f32, 0.0]);
                s.normal.push([0.0, 0.0, 1.0]);
                s.uv.push([x as f32 / n as f32, y as f32 / n as f32]);
            }
        }
        for y in 0..n {
            for x in 0..n {
                let i = (y * (n + 1) + x) as u32;
                let w = (n + 1) as u32;
                s.index.extend([i, i + 1, i + w, i + 1, i + w + 1, i + w]);
            }
        }
        s
    }

    #[test]
    fn aabb_is_the_origin_and_size() {
        assert_eq!(grid(2).aabb(), [0.0, 0.0, 0.0, 2.0, 2.0, 1e-5]);
    }

    #[test]
    fn tangents_without_uvs_are_unit_perpendicular_to_the_normal() {
        let mut s = grid(1);
        s.uv.clear();
        s.ensure_tangents();
        for (t, n) in s.tangent.iter().zip(&s.normal) {
            assert!(dot([t[0], t[1], t[2]], *n).abs() < 1e-5);
        }
    }

    #[test]
    fn tangents_with_uvs_follow_the_u_axis() {
        let mut s = grid(2);
        s.ensure_tangents();
        assert_eq!(s.tangent.len(), s.vertex.len());
        assert!(s.tangent.iter().all(|t| t[0] > 0.9));
    }

    #[test]
    fn optimise_keeps_every_triangle_pointing_at_the_same_positions() {
        let mut s = grid(6);
        let before: Vec<Vec<V3>> = s.index.chunks(3).map(|t| t.iter().map(|&i| s.vertex[i as usize]).collect()).collect();
        let mut lods = s.lods(20.0);
        s.optimize(&mut lods);
        let mut after: Vec<Vec<V3>> = s.index.chunks(3).map(|t| t.iter().map(|&i| s.vertex[i as usize]).collect()).collect();
        let mut before = before;
        before.iter_mut().chain(after.iter_mut()).for_each(|t| {
            let k = t.iter().position(|v| *v == *t.iter().min_by(|a, b| a.partial_cmp(b).unwrap()).unwrap()).unwrap();
            t.rotate_left(k);
        });
        before.sort_by(|a, b| a.partial_cmp(b).unwrap());
        after.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(before, after);
        assert!(s.normal.len() == s.vertex.len() && s.uv.len() == s.vertex.len());
    }

    #[test]
    fn lods_get_coarser_and_sorted_by_edge_length() {
        let s = grid(16);
        let lods = s.lods(20.0);
        assert!(!lods.is_empty());
        assert!(lods.iter().all(|l| l.index.len() < s.index.len()));
        assert!(lods.windows(2).all(|w| w[0].edge_length <= w[1].edge_length));
    }

    #[test]
    fn tiny_meshes_get_no_lods() {
        assert!(grid(1).lods(20.0).is_empty());
    }
}

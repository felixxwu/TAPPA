//! One triangle surface ready for the game: its vertex arrays and triangles, reordered so the GPU reads them fast.

pub type V3 = [f32; 3];

#[derive(Clone, Default)]
pub struct Surface {
    pub vertex: Vec<V3>,
    pub normal: Vec<V3>,
    pub color: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    pub index: Vec<u32>,
}

pub fn normalized(a: V3) -> V3 {
    let l = a[0] * a[0] + a[1] * a[1] + a[2] * a[2];
    if l == 0.0 {
        return a;
    }
    let l = l.sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

impl Surface {
    pub fn aabb(&self) -> [f32; 6] {
        let mut lo = self.vertex.first().copied().unwrap_or([0.0; 3]);
        let mut hi = lo;
        for v in &self.vertex {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        [lo[0], lo[1], lo[2], (hi[0] - lo[0]).max(1e-5), (hi[1] - lo[1]).max(1e-5), (hi[2] - lo[2]).max(1e-5)]
    }

    pub fn optimize(&mut self) {
        let n = self.vertex.len();
        if self.index.is_empty() {
            return;
        }
        self.index = meshopt::optimize_vertex_cache(&self.index, n);
        let remap = meshopt::optimize_vertex_fetch_remap(&self.index, n);
        apply(&mut self.vertex, &remap);
        apply(&mut self.normal, &remap);
        apply(&mut self.color, &remap);
        apply(&mut self.uv, &remap);
        for i in &mut self.index {
            *i = remap[*i as usize];
        }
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
    fn aabb_of_a_surface_with_no_vertices_is_a_point_at_the_origin() {
        assert_eq!(Surface::default().aabb(), [0.0, 0.0, 0.0, 1e-5, 1e-5, 1e-5]);
    }

    #[test]
    fn optimise_keeps_every_triangle_pointing_at_the_same_positions() {
        let mut s = grid(6);
        let before: Vec<Vec<V3>> = s.index.chunks(3).map(|t| t.iter().map(|&i| s.vertex[i as usize]).collect()).collect();
        s.optimize();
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
}

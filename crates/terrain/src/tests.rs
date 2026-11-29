use super::*;
use assets::bake::LevelBake;
use serde_json::json;

fn bake() -> Bake {
    let n = 11usize;
    let mut raw = LevelBake { size: 100.0, step: 10.0, n: n as i64, height_base: 5.0, frame_n: 51, ..Default::default() };
    for _iz in 0..n {
        for ix in 0..n {
            raw.heights.extend_from_slice(&((ix * 100) as u16).to_le_bytes());
        }
    }
    raw.frame = vec![0; 51 * 51 * 4];
    let xs = [-40.0f32, -20.0, 0.0, 20.0, 40.0];
    raw.sx = xs.to_vec();
    raw.sz = vec![0.0; 5];
    raw.sw = vec![3.0; 5];
    raw.sh = vec![2.0; 5];
    raw.sa = xs.iter().map(|x| x + 40.0).collect();
    raw.sc = vec![0; 5];
    raw.st = vec![1.0; 5];
    raw.spawn_nodes = vec![[-40.0, 0.0], [40.0, 0.0]];
    Bake::new(raw)
}

fn terrain() -> Terrain {
    Terrain::new(bake(), &json!({"biomeRle": "ATIAMg=="}), Settings::default(), Tuning::default())
}

fn dummy(n: usize) -> Arrays {
    let count = n * n + perimeter(n).len();
    Arrays { verts: vec![[0.0; 3]; count], colors: vec![[1.0; 4]; count], uvs: vec![[0.0; 2]; count], uv2s: vec![[0.0; 2]; count] }
}

#[test]
fn a_stitched_edge_follows_the_mid_line_and_other_edges_are_untouched() {
    let t = terrain();
    let (n, hl, stride) = (17usize, 1usize, 1.5);
    let m = n + 2;
    let heights: Vec<f32> = (0..m * m).map(|i| (i as f32 * 0.7).sin() * 3.0).collect();
    let verts0: Vec<[f32; 3]> = (0..n * n).map(|i| [0.0, heights[(i / n + 1) * m + i % n + 1], 0.0]).collect();
    let mut verts = verts0.clone();
    t.stitch(&mut verts, &heights, n, hl, stride, 0b0001);
    let r = 4;
    for j in 0..n {
        let j0 = j / r * r;
        let j1 = (j0 + r).min(n - 1);
        let (h0, h1) = (heights[(j0 + 1) * m + 1], heights[(j1 + 1) * m + 1]);
        let want = h0 + (h1 - h0) * ((j - j0) as f32 / r as f32);
        assert!((verts[j * n][1] - want).abs() < 1e-4, "west edge vertex {j}");
        assert_eq!(verts[j * n + n - 1], verts0[j * n + n - 1], "east edge");
        assert_eq!(verts[j], verts0[j], "south edge");
    }
    for i in 0..n * n {
        if (i % n) as f64 * stride >= STITCH_BLEND_M {
            assert_eq!(verts[i], verts0[i], "outside the blend");
        }
    }
}

#[test]
fn an_edge_is_stitched_only_where_no_near_neighbour_is_coming() {
    let t = [5, 5];
    assert_eq!(stitch_mask(t, |_| false), 0b1111);
    assert_eq!(stitch_mask(t, |c| c == [6, 5]), 0b1101);
    assert_eq!(stitch_mask(t, |c| c == [6, 5] || c == [5, 6]), 0b0101);
    assert_eq!(stitch_mask(t, |_| true), 0);
}

#[test]
fn covered_reads_the_tile_bit_of_a_cell() {
    assert!(covered(0b0001, 0, 0, 4, 2));
    assert!(covered(0b0001, 3, 3, 4, 2));
    assert!(!covered(0b0001, 4, 0, 4, 2));
    assert!(covered(0b1000, 4, 4, 4, 2));
    assert!(covered(0b0100, 0, 4, 4, 2));
}

#[test]
fn perimeter_and_indices_have_the_expected_counts() {
    let n = 9;
    assert_eq!(perimeter(n).len(), 4 * (n - 1));
    assert_eq!(indices_for(n).len(), (n - 1) * (n - 1) * 6 + 4 * (n - 1) * 12);
    let max = (n * n + perimeter(n).len()) as i32;
    assert!(indices_for(n).iter().all(|&i| (0..max).contains(&i)));
}

#[test]
fn holes_leave_out_the_covered_cells_and_hang_skirts_round_them() {
    let n = 9;
    let src = dummy(n);
    let whole = coarse_mesh(&src, n, 4, 2, 0, 6.0, &[]).unwrap();
    let holed = coarse_mesh(&src, n, 4, 2, 1, 6.0, &[]).unwrap();
    let covered_cells = 16;
    let skirt_edges = 2 * (n - 1) / 2;
    let border_edges = 2 * (n - 1) / 2;
    assert_eq!(holed.indices.len(), whole.indices.len() - covered_cells * 6 + skirt_edges * 12 - border_edges * 12);
    assert_eq!(holed.arrays.verts.len(), src.verts.len() + skirt_edges * 2);
    assert_eq!(src.verts.len(), dummy(n).verts.len(), "the source arrays are left alone");
}

#[test]
fn hole_skirts_drop_by_the_given_amount_and_draw_flat() {
    let n = 9;
    let holed = coarse_mesh(&dummy(n), n, 4, 2, 1, 6.0, &[]).unwrap();
    let added = &holed.arrays.verts[n * n + perimeter(n).len()..];
    assert!(added.iter().all(|v| v[1] == -6.0));
    assert!(holed.arrays.uv2s[n * n + perimeter(n).len()..].iter().all(|u| u[0] == -1.0));
}

#[test]
fn a_chunk_fully_under_near_tiles_draws_nothing_not_even_a_border_skirt() {
    let n = 9;
    assert!(coarse_mesh(&dummy(n), n, 4, 2, 0b1111, 6.0, &[]).is_none());
    assert!(coarse_mesh(&dummy(n), n, 4, 2, 0b0111, 6.0, &[]).is_some());
}

#[test]
fn a_cell_byte_mask_cuts_like_the_bit_mask() {
    let n = 9;
    let mut cells = vec![0u8; (n - 1) * (n - 1)];
    for z in 0..4 {
        for x in 0..4 {
            cells[z * (n - 1) + x] = 1;
        }
    }
    let by_bits = coarse_mesh(&dummy(n), n, 4, 2, 1, 6.0, &[]).unwrap();
    let by_cells = coarse_mesh(&dummy(n), n, 1, 1, 0, 6.0, &cells).unwrap();
    assert_eq!(by_bits, by_cells);
    assert!(coarse_mesh(&dummy(n), n, 1, 1, 0, 6.0, &vec![1u8; (n - 1) * (n - 1)]).is_none());
}

#[test]
fn a_built_chunk_has_flat_skirts_hanging_below_its_border() {
    let t = terrain();
    for level in [Level::Near, Level::Mid, Level::Far, Level::Horizon] {
        let job = t.job(level, [0, 0]);
        let c = t.build(&job, 0);
        let n = job.n;
        assert_eq!(c.heights.len(), (n + 2 * job.halo).pow(2));
        assert_eq!(c.arrays.verts.len(), n * n + 4 * (n - 1));
        for (k, &src) in perimeter(n).iter().enumerate() {
            let (s, g) = (c.arrays.verts[n * n + k], c.arrays.verts[src as usize]);
            assert_eq!(s[1], g[1] - level.skirt_drop() as f32);
            assert_eq!(c.arrays.uv2s[n * n + k][0], -1.0);
            assert_eq!(c.arrays.colors[n * n + k], c.arrays.colors[src as usize]);
        }
    }
}

#[test]
fn packed_colours_are_finite_and_alpha_is_the_normals_uprightness() {
    let t = terrain();
    let c = t.build(&t.job(Level::Far, [0, 0]), 0);
    let alpha = c.arrays.colors[0][3];
    assert!(alpha > 0.0 && alpha <= 1.0);
    assert!(c.arrays.colors.iter().take(9).all(|c| c.iter().all(|v| v.is_finite())));
}

#[test]
fn snow_follows_the_biome_mask_and_blends_across_its_edge() {
    let t = terrain();
    assert_eq!(t.snow_at(0.0, -40.0), 1.0);
    assert_eq!(t.snow_at(0.0, 40.0), 0.0);
    assert!((t.snow_at(0.0, 0.0) - 0.5).abs() < 1e-9);
}

#[test]
fn snowy_ground_is_drawn_white_in_uv_and_forest_is_not() {
    let t = terrain();
    let snowy = t.build(&t.job(Level::Near, [0, -1]), 0);
    let forest = t.build(&t.job(Level::Near, [0, 1]), 0);
    assert_eq!(snowy.arrays.uvs[0][0], 1.0);
    assert_eq!(forest.arrays.uvs[0], [0.0, 0.0]);
}

#[test]
fn a_near_tiles_collision_is_the_inner_grid_of_its_heights() {
    let t = terrain();
    let tile = [1, 0];
    let job = t.job(Level::Near, tile);
    let built = t.build(&job, 0);
    let c = t.collision_tile(tile, Level::Near);
    let (n, m) = (job.n, job.n + 2);
    assert_eq!(c.n, n);
    assert_eq!(c.stride, 1.5);
    assert_eq!(c.position, [36.0, 0.0, 12.0]);
    for gz in 0..n {
        for gx in 0..n {
            assert_eq!(c.samples[gz * n + gx], built.heights[(gz + 1) * m + gx + 1]);
            let (x, z) = (24.0 + gx as f64 * 1.5, gz as f64 * 1.5);
            assert_eq!(c.samples[gz * n + gx], t.bake.height(x, z) as f32);
        }
    }
}

#[test]
fn a_tiles_collision_from_the_mid_grid_is_the_quarter_of_the_chunk_under_it() {
    let t = terrain();
    let c = t.collision_tile([1, 1], Level::Mid);
    assert_eq!((c.n, c.stride), (5, 6.0));
    for gz in 0..5 {
        for gx in 0..5 {
            let (x, z) = (24.0 + gx as f64 * 6.0, 24.0 + gz as f64 * 6.0);
            assert_eq!(c.samples[gz * 5 + gx], t.bake.height(x, z) as f32);
        }
    }
}

#[test]
fn mesh_height_is_the_grid_at_a_vertex_and_linear_inside_a_triangle() {
    let t = terrain();
    let job = t.job(Level::Mid, [0, 0]);
    let h = t.heights(&job);
    let o = [0.0f32, 0.0];
    assert_eq!(mesh_height(&h, 6.0, 1, o, 96.0, 12.0, 18.0), h[(3 + 1) * 19 + 2 + 1] as f64);
    let (a, b) = (h[(3 + 1) * 19 + 2 + 1] as f64, h[(3 + 1) * 19 + 3 + 1] as f64);
    assert!((mesh_height(&h, 6.0, 1, o, 96.0, 15.0, 18.0) - (a + b) / 2.0).abs() < 1e-9);
}

#[test]
fn chunk_geometry_follows_the_level_settings() {
    let t = terrain();
    let near = t.job(Level::Near, [2, -3]);
    assert_eq!((near.n, near.halo, near.origin, near.tile), (17, 1, [48.0, -72.0], true));
    let far = t.job(Level::Far, [1, 1]);
    assert_eq!((far.n, far.halo, far.origin), (9, 0, [96.0, 96.0]));
    let horizon = t.job(Level::Horizon, [1, 0]);
    assert_eq!((horizon.n, horizon.stride, horizon.origin), (13, 96.0, [1152.0, 0.0]));
    assert_eq!(t.settings.chunk_of_tile([-1, 4]), [-1, 1]);
}

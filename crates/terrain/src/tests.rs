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
    Terrain::new(bake(), Default::default(), &json!({}), Settings::default(), Tuning::default())
}

#[test]
fn a_stitched_edge_follows_the_mid_line_and_other_edges_are_untouched() {
    let t = terrain();
    let (n, stride) = (17usize, 1.5);
    let m = n + 2;
    let heights: Vec<f32> = (0..m * m).map(|i| (i as f32 * 0.7).sin() * 3.0).collect();
    let verts0: Vec<[f32; 3]> = (0..n * n).map(|i| [0.0, heights[(i / n + 1) * m + i % n + 1], 0.0]).collect();
    let mut verts = verts0.clone();
    t.stitch(&mut verts, &heights, n, stride, 0b0001);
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
fn a_stitched_edge_still_ends_on_the_coarse_corner_when_its_length_is_not_a_multiple_of_the_mid_stride() {
    let t = terrain();
    let (n, stride) = (18usize, 1.5);
    let m = n + 2;
    let heights: Vec<f32> = (0..m * m).map(|i| (i as f32 * 0.7).sin() * 3.0).collect();
    let mut verts: Vec<[f32; 3]> = (0..n * n).map(|i| [0.0, heights[(i / n + 1) * m + i % n + 1], 0.0]).collect();
    t.stitch(&mut verts, &heights, n, stride, 0b0001);
    let corner = heights[n * m + 1];
    assert!((verts[(n - 1) * n][1] - corner).abs() < 1e-4, "stitched corner left the coarse line");
}

#[test]
fn a_tile_given_new_edges_is_the_tile_built_with_them() {
    let n = 11usize;
    let mut raw = LevelBake { size: 100.0, step: 10.0, n: n as i64, frame_n: 51, frame: vec![0; 51 * 51 * 4], ..Default::default() };
    for i in 0..n * n {
        raw.heights.extend_from_slice(&((2000.0 + 900.0 * (i as f64 * 0.9).sin()) as u16).to_le_bytes());
    }
    let t = Terrain::new(Bake::new(raw), Default::default(), &json!({}), Settings::default(), Tuning::default());
    let job = t.job(Level::Near, [0, 0]);
    let mut tile = t.build(&job, 0b1111);
    for mask in [0b0101, 0, 0b0010] {
        t.restitch(&mut tile, mask);
        let built = t.build(&job, mask);
        assert_eq!((tile.stitch, &tile.arrays, &tile.heights), (built.stitch, &built.arrays, &built.heights), "edges {mask:04b}");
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
fn a_built_chunk_has_flat_skirts_hanging_below_its_border() {
    let t = terrain();
    for level in [Level::Near, Level::Mid, Level::Far, Level::Horizon] {
        let job = t.job(level, [0, 0]);
        let c = t.build(&job, 0);
        let n = job.n;
        assert_eq!(c.heights.len(), (n + 2 * HALO).pow(2));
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
fn neighbouring_chunks_are_shaded_the_same_along_the_edge_they_share() {
    let n = 41usize;
    let mut raw = LevelBake { size: 400.0, step: 10.0, n: n as i64, frame_n: 51, frame: vec![0; 51 * 51 * 4], ..Default::default() };
    for i in 0..n * n {
        let (x, z) = ((i % n) as f64, (i / n) as f64);
        raw.heights.extend_from_slice(&((2000.0 + 900.0 * (x * 0.9).sin() + 900.0 * (z * 0.7).cos()) as u16).to_le_bytes());
    }
    let t = Terrain::new(Bake::new(raw), Default::default(), &json!({}), Settings::default(), Tuning::default());
    for level in [Level::Near, Level::Mid, Level::Far] {
        let build = |coord| t.build(&t.job(level, coord), 0);
        let (here, east, south) = (build([0, 0]), build([1, 0]), build([0, 1]));
        let n = here.job.n;
        for k in 0..n {
            assert_eq!(here.arrays.colors[k * n + n - 1], east.arrays.colors[k * n], "{level:?} east edge, vertex {k}");
            assert_eq!(here.arrays.colors[(n - 1) * n + k], south.arrays.colors[k], "{level:?} south edge, vertex {k}");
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
fn snow_covers_the_whole_map_or_none_of_it() {
    let t = terrain();
    assert_eq!((t.snow_at(0.0, -40.0), t.snow_at(0.0, 40.0)), (0.0, 0.0));
    t.set_snow(true);
    assert_eq!((t.snow_at(0.0, -40.0), t.snow_at(0.0, 40.0)), (1.0, 1.0));
}

#[test]
fn snowy_ground_is_drawn_white_in_uv_and_forest_is_not() {
    let t = terrain();
    let forest = t.build(&t.job(Level::Near, [0, 1]), 0);
    t.set_snow(true);
    let snowy = t.build(&t.job(Level::Near, [0, -1]), 0);
    assert_eq!(snowy.arrays.uvs[0][0], 1.0);
    assert_eq!(forest.arrays.uvs[0], [0.0, 0.0]);
}

#[test]
fn a_chunks_drawn_height_rides_on_the_deep_snow_but_not_on_the_road() {
    let t = terrain();
    let job = t.job(Level::Near, [0, 0]);
    let (road, field) = ([12.3, 0.4], [12.3, 15.2]);
    let height = |c: &Chunk, at: [f64; 2]| c.drawn_height(0.35, at[0], at[1]);
    let bare = t.build(&job, 0);
    t.set_snow(true);
    let snowy = t.build(&job, 0);
    assert!((height(&bare, field) - t.bake.height(field[0], field[1])).abs() < 1e-3);
    assert!((height(&snowy, field) - height(&bare, field) - 0.35).abs() < 1e-3, "the snow surface is what gets drawn");
    assert!((height(&snowy, road) - height(&bare, road)).abs() < 1e-3, "the road is never raised");
}

#[test]
fn a_near_tiles_collision_is_the_inner_grid_of_its_heights() {
    let t = terrain();
    let tile = [1, 0];
    let job = t.job(Level::Near, tile);
    let built = t.build(&job, 0);
    let c = t.collision_tile(tile, &built);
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
    let c = t.collision_tile([1, 1], &t.build(&t.job(Level::Mid, [0, 0]), 0));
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
    let verts = t.build(&job, 0).arrays.verts;
    let h = |k: usize| verts[k][1] as f64;
    let o = [0.0f32, 0.0];
    let (a, b) = (h(3 * job.n + 2), h(3 * job.n + 3));
    assert_eq!(mesh_height(h, 6.0, o, 96.0, 12.0, 18.0), a);
    assert!((mesh_height(h, 6.0, o, 96.0, 15.0, 18.0) - (a + b) / 2.0).abs() < 1e-9);
}

#[test]
fn chunk_geometry_follows_the_level_settings() {
    let t = terrain();
    let near = t.job(Level::Near, [2, -3]);
    assert_eq!((near.n, near.origin, near.tile), (17, [48.0, -72.0], true));
    let far = t.job(Level::Far, [1, 1]);
    assert_eq!((far.n, far.origin), (9, [96.0, 96.0]));
    let horizon = t.job(Level::Horizon, [1, 0]);
    assert_eq!((horizon.n, horizon.stride, horizon.origin), (13, 96.0, [1152.0, 0.0]));
    assert_eq!(t.settings.chunk_of_tile([-1, 4]), [-1, 1]);
}

#[test]
fn a_terrain_sharing_a_cache_reuses_chunks_the_other_built() {
    let (a, b) = (terrain(), terrain());
    b.use_cache(a.cache());
    let job = a.job(Level::Far, [0, 0]);
    let first = a.build(&job, 0);
    let second = b.build(&job, 0);
    assert_eq!(a.cache().hits(), 1);
    assert_eq!(first.heights, second.heights);
    assert_eq!(first.arrays.verts, second.arrays.verts);
}

#[test]
fn the_cache_tells_snowy_and_bare_chunks_apart() {
    let (a, b) = (terrain(), terrain());
    b.use_cache(a.cache());
    let job = a.job(Level::Far, [0, 0]);
    a.build(&job, 0);
    b.set_snow(true);
    b.build(&job, 0);
    assert_eq!(a.cache().hits(), 0);
}

#[test]
fn a_chunk_is_built_in_the_snow_state_it_is_cached_under() {
    let t = terrain();
    let job = t.job(Level::Far, [0, 0]);
    let all = |c: Chunk, snow: f32| c.arrays.uvs.iter().all(|uv| uv[0] == snow);
    assert!(all(t.build_fresh(&job, 0, true), 1.0));
    t.set_snow(true);
    assert!(all(t.build_fresh(&job, 0, false), 0.0));
}

#[test]
fn the_cache_stays_within_its_capacity() {
    let a = terrain();
    for i in 0..(cache::CAPACITY as i64 + 20) {
        a.build(&a.job(Level::Far, [i, 0]), 0);
    }
    let again = a.cache().hits();
    a.build(&a.job(Level::Far, [0, 0]), 0);
    assert_eq!(a.cache().hits(), again);
}

#[test]
fn asking_for_a_chunk_another_thread_is_building_never_waits_for_it() {
    let t = terrain();
    let job = t.job(Level::Far, [3, 3]);
    let (started, building) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|sc| {
        let t = &t;
        let job = &job;
        sc.spawn(move || {
            t.cache().get_or_build(job, 0, false, || {
                started.send(()).unwrap();
                let waited = held.recv_timeout(std::time::Duration::from_secs(5));
                assert!(waited.is_ok(), "the second caller blocked until this build ended");
                t.build_fresh(job, 0, false)
            });
        });
        building.recv().unwrap();
        t.cache().get_or_build(job, 0, false, || t.build_fresh(job, 0, false));
        release.send(()).unwrap();
    });
}

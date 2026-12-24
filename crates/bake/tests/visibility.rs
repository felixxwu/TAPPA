//! Which baked trees a road viewpoint sees, and when the bake may reuse a saved answer.

use assets::bake::LevelBake;
use bake::visibility::{render_cached, render_rows, AlphaMask};
use std::cell::Cell;

const DRAW_M: f32 = 120.0;
const OPEN: [f32; 2] = [0.0, -100.0];
const BEHIND_RIDGE: [f32; 2] = [0.0, 100.0];
const PAST_DRAW: [f32; 2] = [0.0, -140.0];
const OUT_OF_REACH: [f32; 2] = [2000.0, 0.0];

fn level(ridge_m: f64, trees: &[[f32; 2]]) -> LevelBake {
    let (n, size, step) = (201i64, 300.0, 1.5);
    let mut b = LevelBake { n, size, step, tree_tile_n: 1, tree_kinds: vec!["tree".into()], ..Default::default() };
    for iz in 0..n {
        let z = iz as f64 * step - size / 2.0;
        let h = if (40.0..=60.0).contains(&z) { ridge_m } else { 0.0 };
        for _ in 0..n {
            b.heights.extend(((h * 100.0) as u16).to_le_bytes());
        }
    }
    b.sx = vec![0.0, 2.0, 4.0, 6.0];
    b.sz = vec![0.0; 4];
    b.sw = vec![3.0; 4];
    b.sc = vec![0; 4];
    for [x, z] in trees {
        std::sync::Arc::make_mut(&mut b.tree_xf).extend([4.0, 0.0, 0.0, *x, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0, 4.0, *z]);
        b.tree_kind.push(0);
    }
    b.tree_tile_first = vec![0, trees.len() as i32];
    b
}

fn sheet(alpha: u8) -> Result<AlphaMask, String> {
    Ok(AlphaMask { width: 6, height: 1, alpha: vec![alpha; 6] })
}

fn seen(b: &LevelBake, alpha: u8) -> Vec<i32> {
    render_rows(b, DRAW_M, &|_| sheet(alpha), &[0]).unwrap().remove(0)
}

#[test]
fn a_ridge_hides_the_tree_behind_it_but_not_the_one_in_the_open() {
    let trees = [OPEN, BEHIND_RIDGE];
    assert_eq!(seen(&level(0.0, &trees), 255), [0, 1]);
    assert_eq!(seen(&level(40.0, &trees), 255), [0]);
}

#[test]
fn a_tree_past_the_draw_distance_or_with_a_clear_sheet_is_not_seen() {
    assert_eq!(seen(&level(0.0, &[PAST_DRAW, OPEN]), 255), [1]);
    assert!(seen(&level(0.0, &[OPEN]), 0).is_empty());
}

#[test]
fn saved_rows_are_reused_until_something_in_view_changes() {
    let dir = std::env::temp_dir().join(format!("bake_visibility_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sheet_reads = Cell::new(0);
    let run = |b: &LevelBake| {
        sheet_reads.set(0);
        let rows = render_cached(b, DRAW_M, &|_| { sheet_reads.set(sheet_reads.get() + 1); sheet(255) }, &dir).unwrap();
        let rendered = sheet_reads.get() > 1;
        (rows, rendered)
    };
    assert_eq!(run(&level(0.0, &[OPEN, BEHIND_RIDGE])), (vec![vec![0, 1]], true));
    assert_eq!(run(&level(0.0, &[OPEN, BEHIND_RIDGE])), (vec![vec![0, 1]], false));
    assert_eq!(run(&level(0.0, &[OUT_OF_REACH, OPEN, BEHIND_RIDGE])), (vec![vec![1, 2]], false));
    assert_eq!(run(&level(40.0, &[OPEN, BEHIND_RIDGE])), (vec![vec![0]], true));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

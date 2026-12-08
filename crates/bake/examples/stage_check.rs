//! Scratch: builds Hafren's road graph from the save (no visibility bake) and runs the stage builder on it.
use bake::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use game::world_systems::roads::graph;
use game::world_systems::run::{rng::Rng, stage::{self, Graph}};

fn main() {
    let d: serde_json::Value = serde_json::from_slice(&std::fs::read("tools/levels/hafren_5km.json").unwrap()).unwrap();
    let size = d["size"].as_f64().unwrap();
    let hm = assets::level_json::decode_height(&d).unwrap();
    let g = Ground::build(Terrain::new(size, hm), &chains(&d), parse_patches(&d), parse_yards(&d));
    let r = &g.roads;
    let adj = graph(r);
    let pos: Vec<[f32; 2]> = r.sx.iter().zip(&r.sz).map(|(x, z)| [*x, *z]).collect();
    println!("samples {} junction nodes {}", pos.len(), adj.iter().filter(|a| a.len() > 2).count());
    let mut spacing = 0.0;
    for i in 1..pos.len().min(1000) { spacing += ((pos[i][0]-pos[i-1][0]).powi(2)+(pos[i][1]-pos[i-1][1]).powi(2)).sqrt(); }
    println!("mean spacing {:.2} m", spacing / 999.0);
    let starts: Vec<usize> = d["rallies"].as_array().unwrap().iter().flat_map(|q| ["start", "finish"].map(|k| r.nearest_sample(q[k]["x"].as_f64().unwrap(), q[k]["z"].as_f64().unwrap()))).collect();
    // No visibility bake here, so no ground heights: only the finish's straightness is checked.
    let gr = Graph { pos: &pos, adj: &adj, height: &[] };
    let mut rng = Rng::new(42);
    for k in 0..8 {
        let target = 2000.0 + 500.0 * k as f32;
        let (mut ok, mut lens, mut exits, mut ms) = (0, vec![], 0, 0u128);
        let tries = 40;
        for _ in 0..tries {
            let s = starts[rng.below(starts.len())];
            let t = std::time::Instant::now();
            if let Some(st) = stage::build(&gr, s, None, target, 14.0, 80.0, &Default::default(), &mut rng) {
                ok += 1; lens.push(st.length_m); exits += st.exits.len();
            }
            ms = ms.max(t.elapsed().as_millis());
        }
        let mn = lens.iter().cloned().fold(f32::MAX, f32::min); let mx = lens.iter().cloned().fold(0.0, f32::max);
        println!("stage {k} target {target}: {ok}/{tries} built, length {mn:.0}..{mx:.0}, avg exits {:.1}, slowest {ms} ms", exits as f32 / ok.max(1) as f32);
    }
}

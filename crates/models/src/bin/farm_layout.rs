//! Prints a farmstead's layout for a seed as JSON (courtyard polygon, road, buildings with their footprints), for tools/geo/add_farms.py.
//! Usage: cargo run -p models --release --bin farm_layout <seed>

use models::farms::{footprint, layout};
use serde_json::json;

fn main() {
    let seed: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).expect("usage: farm_layout <seed>");
    let l = layout(seed);
    let slots: Vec<_> = l
        .slots
        .iter()
        .map(|s| {
            let (len, w) = footprint(&s.kind).unwrap();
            json!({ "kind": s.kind, "x": s.x, "z": s.z, "yaw": s.yaw, "l": len, "w": w })
        })
        .collect();
    println!("{}", json!({ "style": l.style, "courtyard": l.courtyard, "road": l.road, "slots": slots }));
}

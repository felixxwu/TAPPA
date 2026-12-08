//! Writes every car's drawn mesh for the aero lab (`build/labs/cars.json`), and with `--profiles` prints each body's shape as text.
//! `cargo run --release -p app --example lab_cars`
use app::viewer::{load_car_source, Paths};
use models::aero::Body;
use serde_json::json;

fn base64(b: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = c.iter().enumerate().fold(0u32, |n, (i, &v)| n | (v as u32) << (16 - 8 * i));
            (0..4).map(move |i| if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
        })
        .collect()
}

fn main() {
    let profiles = std::env::args().any(|a| a == "--profiles");
    let paths = Paths::default();
    let mut cars = Vec::new();
    for spec in &config::Catalogue::authored().cars {
        let text = |k: &str| spec.get(k).and_then(config::Value::as_str).unwrap_or("").to_string();
        let id = text("id");
        let source = pollster::block_on(load_car_source(&paths, &id)).unwrap_or_else(|e| panic!("{id}: {e}"));
        let mut body = Vec::new();
        let parts: Vec<serde_json::Value> = source
            .parts
            .iter()
            .map(|p| {
                if !p.wheel {
                    body.extend(p.indices.iter().flat_map(|&i| p.vertices[i as usize].pos));
                }
                let hub = if p.wheel { source.wheels[p.wheel_index].hub } else { [0.0; 3] };
                let pos: Vec<f32> = p.indices.iter().flat_map(|&i| std::array::from_fn::<f32, 3, _>(|k| p.vertices[i as usize].pos[k] + hub[k])).collect();
                let uv: Vec<f32> = p.indices.iter().flat_map(|&i| [p.vertices[i as usize].u, p.vertices[i as usize].v]).collect();
                // The imported texture names its source image, which the page shows as it is.
                let image = p.texture.as_ref().filter(|_| !p.wheel).and_then(|t| std::fs::read(t.source.trim_start_matches("res://")).ok().map(|b| (t.source.ends_with(".png"), b)));
                let image = image.map(|(png, b)| format!("data:image/{};base64,{}", if png { "png" } else { "jpeg" }, base64(&b)));
                json!({"positions": pos, "uvs": uv, "wheel": p.wheel, "color": p.color, "image": image})
            })
            .collect();
        if profiles {
            print_profile(&id, &text("name"), &body);
        }
        cars.push(json!({"id": id, "name": text("name"), "parts": parts, "body": body}));
    }
    std::fs::create_dir_all("build/labs").unwrap();
    std::fs::write("build/labs/cars.json", serde_json::to_string(&cars).unwrap()).unwrap();
    eprintln!("wrote build/labs/cars.json");
}

fn print_profile(id: &str, name: &str, tris: &[f32]) {
    let body = Body(tris);
    let range = |k: usize| tris.chunks_exact(3).map(|p| p[k] as f64).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let ((x0, x1), (y0, y1), (z0, z1)) = (range(0), range(1), range(2));
    println!("\n== {id} ({name}) x {x0:.2}..{x1:.2}  y {y0:.2}..{y1:.2}  z {z0:.2}..{z1:.2} (front is -z)");
    let show = |v: Option<f64>| v.map_or("  -  ".to_string(), |v| format!("{v:5.2}"));
    println!("top surface height: z | x=0 | x=0.3 | x=0.6");
    let mut z = z0 + 0.02;
    while z < z1 {
        println!("  {z:5.2} | {} | {} | {}", show(body.top(0.0, z)), show(body.top(0.3, z)), show(body.top(0.6, z)));
        z += 0.15;
    }
    println!("foremost z at height y: y | x=0 | x=0.3 | x=0.6 | x=0.8");
    let mut y = y0 + 0.02;
    while y < y0 + 0.7 {
        println!("  {y:5.2} | {} | {} | {} | {}", show(body.nose(0.0, y)), show(body.nose(0.3, y)), show(body.nose(0.6, y)), show(body.nose(0.8, y)));
        y += 0.08;
    }
}

//! Compares the CPU visibility render with the rows in a level bake: vis_check [bake.bin] [step] [draw_m]

use bake::visibility::{self, AlphaMask};

fn alpha(kind: &str) -> Result<AlphaMask, String> {
    let path = if kind.contains('/') { format!("tools/{kind}") } else { format!("textures/{kind}") };
    let file = std::fs::File::open(&path).map_err(|e| format!("{path}: {e}"))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().map_err(|e| format!("{path}: {e}"))?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("no output buffer")?];
    let info = r.next_frame(&mut buf).map_err(|e| format!("{path}: {e}"))?;
    let ch = info.color_type.samples();
    let alpha = match ch {
        4 => buf.chunks(4).map(|p| p[3]).collect(),
        2 => buf.chunks(2).map(|p| p[1]).collect(),
        _ => vec![255; info.width as usize * info.height as usize],
    };
    Ok(AlphaMask { width: info.width as usize, height: info.height as usize, alpha })
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let path = a.get(1).cloned().unwrap_or("tools/levels/hafren_5km.bake.bin".into());
    let step: usize = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(40);
    let draw: f32 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(1500.0);
    let b = assets::bake::LevelBake::load(&std::fs::read(path).unwrap()).unwrap();
    let rows: Vec<usize> = (0..visibility::row_count(&b)).step_by(step).collect();
    let t = std::time::Instant::now();
    let got = visibility::render_rows(&b, draw, &alpha, &rows).unwrap();
    println!("{} rows in {:.1}s", rows.len(), t.elapsed().as_secs_f32());
    let (mut miss, mut extra, mut total, mut bad_rows) = (0, 0, 0, 0);
    for (k, &r) in rows.iter().enumerate() {
        let want = b.decoded_row(r as i64);
        let m: Vec<i32> = want.iter().filter(|i| got[k].binary_search(i).is_err()).copied().collect();
        let e: Vec<i32> = got[k].iter().filter(|i| want.binary_search(i).is_err()).copied().collect();
        total += want.len();
        miss += m.len();
        extra += e.len();
        if !m.is_empty() || !e.is_empty() {
            bad_rows += 1;
            if bad_rows <= 10 {
                println!("row {r}: baked {} cpu {} missing {} {:?} extra {} {:?}", want.len(), got[k].len(), m.len(), &m[..m.len().min(5)], e.len(), &e[..e.len().min(5)]);
            }
        }
    }
    println!("rows differing {bad_rows}/{}; ids total {total} missing {miss} extra {extra}", rows.len());
}

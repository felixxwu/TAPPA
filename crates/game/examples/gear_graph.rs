//! Draws every car's rpm against speed in each gear, stock and with the Gearbox upgrade (`features/debug-tools.md`, "Gear graph").
use config::{Catalogue, Config, Value as C};
use game::fitting;
use std::fmt::Write;

const W: f64 = 640.0;
const H: f64 = 260.0;
const LEFT: f64 = 50.0;
const TOP: f64 = 60.0;
const MPS_PER_MPH: f64 = 0.44704;
const OUT: &str = "build/gear_graph.html";

fn gear_tops_mph(c: &Config) -> Vec<f64> {
    let wheel_mps = c.f64("redline_rpm") * std::f64::consts::TAU / 60.0 * c.f64("wheel_radius") / c.f64("final_drive");
    c.get("gear_ratios").and_then(C::as_list).into_iter().flatten().filter_map(C::as_f64).map(|g| wheel_mps / g / MPS_PER_MPH).collect()
}

fn plot(title: &str, tops: &[f64], redline: f64, upshift: f64, max_mph: f64) -> String {
    let x = |mph: f64| LEFT + mph / max_mph * (W - LEFT - 20.0);
    let y = |rpm: f64| H - 30.0 - rpm / redline * (H - 30.0 - TOP);
    let mut s = format!("<svg viewBox='0 0 {W} {H}'><text x='{LEFT}' y='18' class='title'>{title}</text>");
    for mph in (0..=max_mph as usize).step_by(20) {
        let px = x(mph as f64);
        let _ = write!(s, "<line x1='{px}' x2='{px}' y1='{TOP}' y2='{}' class='grid'/><text x='{px}' y='{}' class='mid'>{mph}</text>", y(0.0), H - 14.0);
    }
    for rpm in (0..=redline as usize).step_by(1000) {
        let py = y(rpm as f64);
        let _ = write!(s, "<line x1='{LEFT}' x2='{}' y1='{py}' y2='{py}' class='grid'/><text x='{}' y='{}' class='end'>{rpm}</text>", x(max_mph), LEFT - 5.0, py + 4.0);
    }
    for (rpm, class) in [(redline, "red"), (redline * upshift, "auto")] {
        let _ = write!(s, "<line x1='{LEFT}' x2='{}' y1='{1}' y2='{1}' class='{class}'/>", x(max_mph), y(rpm));
    }
    for (i, &top) in tops.iter().enumerate() {
        let from = if i == 0 { 0.0 } else { tops[i - 1] };
        let (hue, landed) = (230.0 - 230.0 * i as f64 / (tops.len() - 1).max(1) as f64, redline * from / top);
        let _ = write!(
            s,
            "<g style='--c:hsl({hue} 80% 45%)'><line x1='{x0}' y1='{y0}' x2='{x2}' y2='{y2}' class='whole'/><line x1='{x1}' y1='{y2}' x2='{x1}' y2='{y1}' class='drop'/><line x1='{x1}' y1='{y1}' x2='{x2}' y2='{y2}' class='gear'/><text x='{x2}' y='{}' class='mid'>{}</text><text x='{x2}' y='{}' class='mid'>{top:.0}</text></g>",
            y(redline) - 19.0, i + 1, y(redline) - 6.0, y2 = y(redline), y1 = y(landed), y0 = y(0.0), x0 = x(0.0), x1 = x(from), x2 = x(top),
        );
    }
    s + "</svg>"
}

fn main() {
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    let (cat, cfg) = (Catalogue::authored(), Config::defaults());
    let text = |s: &C, k: &str| s.get(k).and_then(C::as_str).unwrap_or("").to_string();
    let ids: Vec<String> = cat.cars.iter().map(|s| text(s, "id")).collect();
    if let Some(unknown) = wanted.iter().find(|w| !ids.contains(w)) {
        eprintln!("no car {unknown:?}; the cars are {}", ids.join(" "));
        std::process::exit(1);
    }
    let mut page = String::from("<!doctype html><meta charset='utf-8'><title>Gear graph</title><style>body{font:13px system-ui;margin:16px;background:#fff;color:#222}main{display:grid;grid-template-columns:1fr 1fr;gap:12px}svg{width:100%}text{font-size:11px;fill:#555}.title{font-size:14px;font-weight:600;fill:#222}.mid{text-anchor:middle}.end{text-anchor:end}g text{fill:var(--c);font-weight:700}.grid{stroke:#e5e5e5}.red{stroke:#d22}.auto{stroke:#888;stroke-dasharray:6 4}.gear{stroke:var(--c);stroke-width:3}.whole{stroke:var(--c);opacity:.3}.drop{stroke:#999;stroke-dasharray:2 3}</style><p>rpm against mph. Each line is a gear, labelled with its number and its speed at the limiter (red). Dotted: the rev drop when changing up at the limiter. Dashed: where the automatic gearbox changes up.</p><main>");
    for (spec, id) in cat.cars.iter().zip(&ids).filter(|(_, id)| wanted.is_empty() || wanted.contains(id)) {
        let boxes = [("stock", 1), ("Gearbox upgrade", 2)].map(|(label, level)| {
            let c = fitting::field(&cat, &cfg, &cfg, &fitting::record(id, &[("gearbox".into(), level)])).unwrap().cfg;
            (label, gear_tops_mph(&c), c)
        });
        let max_mph = boxes.iter().flat_map(|(_, tops, _)| tops).fold(0.0, |a: f64, b| a.max(*b)) * 1.03;
        for (label, tops, c) in &boxes {
            page += &plot(&format!("{} ({id}), {label}", text(spec, "name")), tops, c.f64("redline_rpm"), c.f64("upshift_redline_fraction"), max_mph);
            println!("{id:<11} {label:<16} {}", tops.iter().map(|t| format!("{t:>4.0}")).collect::<String>());
        }
    }
    std::fs::create_dir_all("build").unwrap();
    std::fs::write(OUT, page + "</main>").unwrap();
    println!("wrote {OUT}");
}

//! Dust, tyre marks, wheel debris, engine smoke and exhaust flames against Godot's nodes driven over scripted drives (`tools/parity/effects.gd` -> build/parity/effects.jsonl).

use config::Config;
use glam::{Mat3, Vec3, Vec4};
use render::emitters::{flame_frame, CarIn, Dust, EngineSmoke, Flames, Marks, Params, WheelDebris, WheelIn};
use render::effects::Weather;
use serde_json::Value;
use std::collections::BTreeMap;

const POS_TOL: f32 = 2e-4;
const BUF_TOL: f32 = 2e-4;

fn f(v: &Value) -> f32 {
    f32::from_bits(u32::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn f64v(v: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn vec3(v: &Value) -> Vec3 {
    let a = floats(v);
    Vec3::new(a[0], a[1], a[2])
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol * (1.0 + b.abs())
}

fn assert_vec(ctx: &str, what: &str, got: Vec3, want: Vec3) {
    assert!(close(got.x, want.x, POS_TOL) && close(got.y, want.y, POS_TOL) && close(got.z, want.z, POS_TOL), "{ctx}: {what} {got:?} != {want:?}");
}

fn assert_buffer(ctx: &str, got: &[f32; 16], want: &[f32]) {
    for i in 0..16 {
        assert!(close(got[i], want[i], BUF_TOL), "{ctx}: buffer[{i}] {} != {} (got {got:?}, want {want:?})", got[i], want[i]);
    }
}

fn wheels(row: &Value) -> Vec<WheelIn> {
    row["in"]["wheels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let surf = floats(&w["surf"]);
            WheelIn {
                contact: w["c"].as_bool().unwrap(),
                pos: vec3(&w["p"]),
                vel: vec3(&w["v"]),
                forward: vec3(&w["fwd"]),
                omega: f64v(&w["om"]),
                grip_usage: f64v(&w["gu"]),
                long_grip_usage: f64v(&w["lu"]),
                force_n: f64v(&w["fn"]),
                driven: w["drv"].as_bool().unwrap(),
                front: w["front"].as_bool().unwrap(),
                surf: [surf[0], surf[1]],
            }
        })
        .collect()
}

fn car(row: &Value) -> CarIn {
    let t = floats(&row["in"]["car"]);
    let eng = row["in"]["eng"].as_array().unwrap();
    CarIn {
        basis: Mat3::from_cols(Vec3::new(t[0], t[1], t[2]), Vec3::new(t[3], t[4], t[5]), Vec3::new(t[6], t[7], t[8])),
        origin: Vec3::new(t[9], t[10], t[11]),
        vel: vec3(&row["in"]["vel"]),
        misfires: eng[0].as_i64().unwrap(),
        limiter_cuts: eng[1].as_i64().unwrap(),
        nitrous: eng[2].as_bool().unwrap(),
    }
}

struct Scenario {
    name: String,
    params: Params,
    dust: Dust,
    marks: Marks,
    debris: WheelDebris,
    smoke: Option<EngineSmoke>,
    flames: Option<Flames>,
    smoke_local: Vec3,
    pipes: Vec<Vec4>,
    seed: i64,
}

impl Scenario {
    fn new(head: &Value) -> Scenario {
        let mut params = Params::from_config(&Config::defaults());
        params.wet = head["wet"].as_bool().unwrap();
        params.sun_mult = f(&head["sun"]);
        params.deep_snow_drag = f(&head["snow"]) as f64;
        let seed = head["seed"].as_i64().unwrap();
        let pipes = head["pipes"].as_array().unwrap().iter().map(|p| {
            let a = floats(p);
            Vec4::new(a[0], a[1], a[2], a[3])
        });
        Scenario {
            name: head["scenario"].as_str().unwrap().to_string(),
            dust: Dust::new(&params, seed),
            marks: Marks::default(),
            debris: WheelDebris::new(&params, seed),
            smoke: None,
            flames: None,
            smoke_local: vec3(&head["smoke_local"]),
            pipes: pipes.collect(),
            params,
            seed,
        }
    }
}

fn spawned(ctx: &str, what: &str, born: Vec<usize>, want: &Value, read: impl Fn(usize) -> (Vec3, Option<Vec3>, f32, [f32; 16])) {
    let mut got: Vec<usize> = born;
    got.sort();
    got.dedup();
    let mut want: Vec<&Value> = want.as_array().unwrap().iter().collect();
    want.sort_by_key(|w| w[0].as_u64().unwrap());
    let slots: Vec<usize> = want.iter().map(|w| w[0].as_u64().unwrap() as usize).collect();
    assert_eq!(got, slots, "{ctx}: {what} spawned slots");
    for (slot, w) in slots.iter().zip(want) {
        let (pos, vel, life, buf) = read(*slot);
        let ctx = format!("{ctx} {what} slot {slot}");
        assert_vec(&ctx, "pos", pos, vec3(&w[1]));
        if let Some(v) = vel {
            assert_vec(&ctx, "vel", v, vec3(&w[2]));
        }
        assert!(close(life, f(&w[3]), 1e-5), "{ctx}: life {life} != {}", f(&w[3]));
        assert_buffer(&ctx, &buf, &floats(&w[4]));
    }
}

fn live_set(ctx: &str, what: &str, got: BTreeMap<usize, (Vec3, f32, [f32; 16])>, want: &Value) {
    let want = want.as_array().unwrap();
    let slots: Vec<usize> = want.iter().map(|w| w[0].as_u64().unwrap() as usize).collect();
    assert_eq!(got.keys().copied().collect::<Vec<_>>(), slots, "{ctx}: {what} live slots");
    for w in want {
        let slot = w[0].as_u64().unwrap() as usize;
        let (pos, life, buf) = &got[&slot];
        let ctx = format!("{ctx} {what} slot {slot}");
        assert_vec(&ctx, "pos", *pos, vec3(&w[1]));
        assert!(close(*life, f(&w[2]), 1e-4), "{ctx}: life {life} != {}", f(&w[2]));
        assert_buffer(&ctx, buf, &floats(&w[3]));
    }
}

#[test]
fn effects_match_godot_every_tick() {
    let Some(path) = parity::reference("effects.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let dt = 1.0f64 / 60.0;
    let mut sc: Option<Scenario> = None;
    let mut seen = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        if row.get("weather").is_some() {
            continue;
        }
        if row.get("scenario").is_some() {
            sc = Some(Scenario::new(&row));
            continue;
        }
        let s = sc.as_mut().unwrap();
        let ctx = format!("{} tick {}", s.name, row["t"]);
        let (w, c) = (wheels(&row), car(&row));
        let p = s.params.clone();

        let born = s.dust.tick(&p, dt, &w);
        let pool = &s.dust.pool.items;
        spawned(&ctx, "dust", born, &row["dust"], |i| (pool[i].pos, Some(pool[i].vel), pool[i].life, pool[i].buffer(&p)));

        let born = s.debris.tick(&p, dt, &w);
        let pool = &s.debris.pool.items;
        spawned(&ctx, "debris", born, &row["wp"], |i| (pool[i].pos, Some(pool[i].vel), pool[i].life, pool[i].buffer()));

        let (seed, local) = (s.seed, s.smoke_local);
        let smoke = s.smoke.get_or_insert_with(|| EngineSmoke::new(&p, seed, 0));
        let born = smoke.tick(&p, dt, &c, local);
        let pool = &smoke.pool.items;
        spawned(&ctx, "smoke", born, &row["es"], |i| (pool[i].pos, Some(pool[i].vel), pool[i].life, pool[i].buffer(&p)));

        let pipes = s.pipes.clone();
        let flames = s.flames.get_or_insert_with(|| Flames::new(seed, pipes, 0));
        flames.tick(&p, dt, &c);

        let laid = s.marks.tick(&p, &c, &w);
        let want = row["seg"].as_array().unwrap();
        assert_eq!(laid.len(), want.len(), "{ctx}: segments laid");
        for ((k, pt), seg) in laid.iter().zip(want) {
            assert_eq!(*k as u64, seg[0].as_u64().unwrap(), "{ctx}: segment wheel");
            assert_vec(&ctx, "mark left", pt.left, vec3(&seg[1]));
            assert_vec(&ctx, "mark right", pt.right, vec3(&seg[2]));
            assert_eq!(pt.connected, seg[3].as_bool().unwrap(), "{ctx}: mark connected");
            assert!(close(pt.alpha, floats(&seg[4])[3], 1e-5), "{ctx}: mark alpha {} != {}", pt.alpha, floats(&seg[4])[3]);
        }

        let ex = row["ex"].as_array().unwrap();
        let fl = s.flames.as_ref().unwrap();
        assert_eq!(fl.lit, ex[0].as_bool().unwrap(), "{ctx}: flame lit");
        assert!(close(fl.burn as f32, f(&ex[1]), 1e-5), "{ctx}: burn timer {} != {}", fl.burn, f(&ex[1]));
        assert_eq!(fl.frame as u64, ex[2].as_u64().unwrap(), "{ctx}: flame frame");
        assert!(close(fl.flash_left as f32, f(&ex[3]), 1e-5), "{ctx}: flash left {} != {}", fl.flash_left, f(&ex[3]));
        assert_vec(&ctx, "flash pos", fl.flash_pos, vec3(&ex[4]));

        if let Some(cp) = row.get("cp") {
            let dust: BTreeMap<_, _> = s.dust.pool.items.iter().enumerate().filter(|(_, q)| q.life > 0.0).map(|(i, q)| (i, (q.pos, q.life, q.buffer(&p)))).collect();
            live_set(&ctx, "dust", dust, &cp["dust"]);
            let debris: BTreeMap<_, _> = s.debris.pool.items.iter().enumerate().filter(|(_, q)| q.life > 0.0).map(|(i, q)| (i, (q.pos, q.life, q.buffer()))).collect();
            live_set(&ctx, "debris", debris, &cp["wp"]);
            let smoke: BTreeMap<_, _> = s.smoke.as_ref().unwrap().pool.items.iter().enumerate().filter(|(_, q)| q.life > 0.0).map(|(i, q)| (i, (q.pos, q.life, q.buffer(&p)))).collect();
            live_set(&ctx, "smoke", smoke, &cp["es"]);
        }
        seen += 1;
    }
    assert!(seen > 0, "effects.jsonl held no ticks");
}

#[test]
fn flame_frames_match_godot() {
    let Some(path) = parity::reference("effects.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let head: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    let p = Params::from_config(&Config::defaults());
    let frames = head["flame_frames"].as_array().unwrap();
    assert_eq!(frames.len(), p.flame_frames);
    for (i, hex) in frames.iter().enumerate() {
        let want: Vec<u8> = hex.as_str().unwrap().as_bytes().chunks(2).map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap()).collect();
        let got: Vec<u8> = flame_frame(&p, i).iter().flatten().copied().collect();
        assert_eq!(got.len(), want.len(), "flame frame {i} size");
        let off = got.iter().zip(&want).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 1).count();
        assert_eq!(off, 0, "flame frame {i}: {off} bytes differ by more than one level");
    }
}

#[test]
fn weather_fields_match_godot() {
    let Some(path) = parity::reference("effects.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    let args = [("rain", 600usize, 0.0f32, 0.0f32), ("sand", 500, 45.0, 10.0), ("snow", 1800, 200.0, 2.4)];
    for (field, (kind, count, wind, speed)) in last["weather"].as_array().unwrap().iter().zip(args) {
        assert_eq!(field["kind"].as_str().unwrap(), kind);
        let w = Weather::spawn(kind, count, wind, speed).unwrap();
        assert_eq!(w.amount as u64, field["amount"].as_u64().unwrap(), "{kind} amount");
        assert!(close(w.lifetime, f(&field["lifetime"]), 1e-6), "{kind} lifetime");
        assert_vec(kind, "box", w.half_box, vec3(&field["box"]));
        assert_vec(kind, "dir", w.dir, vec3(&field["dir"]));
        assert!(close(w.spread_deg, f(&field["spread"]), 1e-6), "{kind} spread");
        assert!(close(w.vmin, f(&field["vmin"]), 1e-5) && close(w.vmax, f(&field["vmax"]), 1e-5), "{kind} speed range");
        let quad = floats(&field["quad"]);
        assert!(close(w.quad[0], quad[0], 1e-6) && close(w.quad[1], quad[1], 1e-6), "{kind} quad");
        let color = floats(&field["color"]);
        for i in 0..4 {
            assert!(close(w.color[i], color[i], 1e-5), "{kind} colour {i}");
        }
    }
}

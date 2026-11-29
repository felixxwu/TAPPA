//! Checks gdcompat against what Godot 4.6.3 wrote to build/parity/gdcompat.jsonl (bit-exact except where noted).

use gdcompat::*;
use serde_json::Value;

fn strs(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect()
}

fn f32s(v: &Value) -> Vec<f32> {
    strs(v).iter().map(|s| f32::from_bits(u32::from_str_radix(s, 16).unwrap())).collect()
}

fn f64s(v: &Value) -> Vec<f64> {
    strs(v).iter().map(|s| f64::from_bits(u64::from_str_radix(s, 16).unwrap())).collect()
}

fn bits32(v: f32) -> String {
    format!("{:08x}", v.to_bits())
}

fn bits64(v: f64) -> String {
    format!("{:016x}", v.to_bits())
}

fn vec_bits(v: Vec3) -> Vec<String> {
    vec![bits32(v.x), bits32(v.y), bits32(v.z)]
}

fn basis_bits(b: &Basis) -> Vec<String> {
    (0..3).flat_map(|i| vec_bits(b.column(i))).collect()
}

fn xform_bits(t: &Transform3D) -> Vec<String> {
    let mut v = basis_bits(&t.basis);
    v.extend(vec_bits(t.origin));
    v
}

fn v3(a: &[f32], i: usize) -> Vec3 {
    Vec3::new(a[i], a[i + 1], a[i + 2])
}

fn basis(a: &[f32], i: usize) -> Basis {
    Basis::from_columns(v3(a, i), v3(a, i + 3), v3(a, i + 6))
}

fn xform(a: &[f32], i: usize) -> Transform3D {
    Transform3D::new(basis(a, i), v3(a, i + 9))
}

fn one(b: bool) -> String {
    format!("{:08x}", u32::from(b))
}

fn rng_expected(seed: i64) -> Vec<String> {
    let mut r = Rng::new(seed as u64);
    let mut out = Vec::new();
    for _ in 0..8 {
        out.push(format!("{:08x}", r.randi()));
    }
    for _ in 0..8 {
        out.push(bits32(r.randf()));
    }
    for _ in 0..8 {
        out.push(bits32(r.randf_range(-3.5, 7.25)));
    }
    for _ in 0..8 {
        out.push(format!("{:08x}", r.randi_range(-5, 10) as u32));
    }
    let saved = r.state();
    out.push(format!("{saved:016x}"));
    for _ in 0..4 {
        out.push(format!("{:08x}", r.randi()));
    }
    r.set_state(saved);
    for _ in 0..4 {
        out.push(format!("{:08x}", r.randi()));
    }
    out
}

fn compute(op: &str, a: &[f32]) -> Vec<String> {
    match op {
        "vadd" => vec_bits(v3(a, 0) + v3(a, 3)),
        "vsub" => vec_bits(v3(a, 0) - v3(a, 3)),
        "vmul" => vec_bits(v3(a, 0) * v3(a, 3)),
        "vdot" => vec![bits32(v3(a, 0).dot(v3(a, 3)))],
        "vcross" => vec_bits(v3(a, 0).cross(v3(a, 3))),
        "vdistance_to" => vec![bits32(v3(a, 0).distance_to(v3(a, 3)))],
        "vlerp" => vec_bits(v3(a, 0).lerp(v3(a, 3), a[6])),
        "vmul_s" => vec_bits(v3(a, 0) * a[3]),
        "vdiv_s" => vec_bits(v3(a, 0) / a[3]),
        "vlimit_length" => vec_bits(v3(a, 0).limit_length(a[3].abs())),
        "vrotated_up" => vec_bits(v3(a, 0).rotated(Vec3::UP, a[3])),
        "vrotated_right" => vec_bits(v3(a, 0).rotated(Vec3::RIGHT, a[3])),
        "vlength" => vec![bits32(v3(a, 0).length())],
        "vlength_squared" => vec![bits32(v3(a, 0).length_squared())],
        "vnormalized" => vec_bits(v3(a, 0).normalized()),
        "vis_zero_approx" => vec![one(v3(a, 0).is_zero_approx())],
        "bxform" => vec_bits(basis(a, 0).xform(v3(a, 9))),
        "bxform_inv" => vec_bits(basis(a, 0).xform_inv(v3(a, 9))),
        "bmul" => basis_bits(&(basis(a, 0) * basis(a, 9))),
        "binverse" => basis_bits(&basis(a, 0).inverse()),
        "btransposed" => basis_bits(&basis(a, 0).transposed()),
        "bdeterminant" => vec![bits32(basis(a, 0).determinant())],
        "bscaled" => basis_bits(&basis(a, 0).scaled(v3(a, 9))),
        "baxis_angle" => basis_bits(&Basis::axis_angle(v3(a, 0), a[3])),
        "txform" => vec_bits(xform(a, 0).xform(v3(a, 12))),
        "txform_inv" => vec_bits(xform(a, 0).xform_inv(v3(a, 12))),
        "tmul" => xform_bits(&(xform(a, 0) * xform(a, 12))),
        "taffine_inverse" => xform_bits(&xform(a, 0).affine_inverse()),
        "tinverse" => xform_bits(&xform(a, 0).inverse()),
        _ => panic!("unknown op {op}"),
    }
}

fn scalar(op: &str, a: &[f64]) -> Vec<String> {
    let r = match op {
        "smoothstep" => smoothstep(a[0], a[1], a[2]),
        "lerpf" => lerpf(a[0], a[1], a[2]),
        "move_toward" => move_toward(a[0], a[1], a[2].abs()),
        "clampf" => clampf(a[0], a[1].min(a[2]), a[1].max(a[2])),
        "fposmod" => fposmod(a[0], a[1]),
        "wrapf" => wrapf(a[0], a[1].min(a[2]), a[1].max(a[2])),
        _ => panic!("unknown op {op}"),
    };
    vec![bits64(r)]
}

#[test]
fn matches_godot() {
    let Some(path) = parity::reference("gdcompat.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut failures = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let case: Value = serde_json::from_str(line).unwrap();
        let op = case["op"].as_str().unwrap();
        let want: Vec<String> = strs(&case["out"]).iter().map(|s| s.to_string()).collect();
        let got = match op {
            "rng" => rng_expected(case["seed"].as_i64().unwrap()),
            "fnv" => vec![format!("{:08x}", fnv1a32(case["text"].as_str().unwrap()))],
            "color" => {
                let c = Color::html(case["text"].as_str().unwrap());
                [c.r, c.g, c.b, c.a].iter().map(|v| bits32(*v)).collect()
            }
            "smoothstep" | "lerpf" | "move_toward" | "clampf" | "fposmod" | "wrapf" => {
                scalar(op, &f64s(&case["in"]))
            }
            _ => compute(op, &f32s(&case["in"])),
        };
        *counts.entry(op.to_string()).or_default() += 1;
        if got != want {
            failures.push(format!("line {}: {op} in={} want={want:?} got={got:?}", n + 1, case["in"]));
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ, first: {}", failures.len(), text.lines().count(), failures[0]);
    for op in ["rng", "fnv", "color", "smoothstep", "vrotated_up", "binverse", "tmul", "txform_inv"] {
        assert!(counts.contains_key(op), "no {op} cases in the reference");
    }
}

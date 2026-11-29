//! Checks gdcompat's Variant hash, scatter helpers and RNG streams against build/parity/variant_hash.jsonl (bit-exact).

use gdcompat::hash::{hash, Value};
use gdcompat::streams::{cell_of, hash01, make_stream};
use serde_json::Value as J;

fn ints(v: &J) -> Vec<i64> {
    v.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect()
}

#[test]
fn matches_godot() {
    let Some(path) = parity::reference("variant_hash.jsonl") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut failures = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let c: J = serde_json::from_str(line).unwrap();
        let op = c["op"].as_str().unwrap();
        let (got, want): (Vec<String>, Vec<String>) = match op {
            "int" => {
                let i: i64 = c["in"].as_str().unwrap().parse().unwrap();
                (vec![format!("{:08x}", hash(&Value::Int(i)))], vec![c["out"].as_str().unwrap().into()])
            }
            "float" => {
                let f = f64::from_bits(u64::from_str_radix(c["in"].as_str().unwrap(), 16).unwrap());
                (vec![format!("{:08x}", hash(&Value::Float(f)))], vec![c["out"].as_str().unwrap().into()])
            }
            "string" => {
                (vec![format!("{:08x}", hash(&Value::Str(c["in"].as_str().unwrap())))], vec![c["out"].as_str().unwrap().into()])
            }
            "array" => {
                let a = Value::Array(ints(&c["in"]).into_iter().map(Value::Int).collect());
                (vec![format!("{:08x}", hash(&a))], vec![c["out"].as_str().unwrap().into()])
            }
            "hash01" => {
                let a = ints(&c["in"]);
                (vec![format!("{:016x}", hash01(a[0], a[1], a[2], a[3]).to_bits())], vec![c["out"].as_str().unwrap().into()])
            }
            "cell_of" => {
                let p: Vec<f32> = c["in"].as_array().unwrap().iter().map(|s| f32::from_bits(u32::from_str_radix(s.as_str().unwrap(), 16).unwrap())).collect();
                let (x, z) = cell_of(p[0], p[1]);
                (vec![x.to_string(), z.to_string()], ints(&c["out"]).iter().map(|v| v.to_string()).collect())
            }
            "stream" => {
                let mut g = make_stream(c["seed"].as_str().unwrap().parse().unwrap(), c["name"].as_str().unwrap(), c["id"].as_i64().unwrap());
                let got = (0..4).map(|_| format!("{:08x}", g.randi())).collect();
                (got, c["out"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect())
            }
            _ => panic!("unknown op {op}"),
        };
        *counts.entry(op.to_string()).or_default() += 1;
        if got != want {
            failures.push(format!("line {n} {op}: got {got:?} want {want:?} ({line})"));
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ ({counts:?}); first: {:?}", failures.len(), text.lines().count(), &failures[..failures.len().min(5)]);
}

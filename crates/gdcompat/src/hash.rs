//! Godot's `hash()` (Variant::hash, 4.6) for the values scripts pass it: int, float, String and Arrays of those.
//! Callers in scripts/: `ScatterMath.hash01` (array of 4 ints), `level_rallies.gd` and `level_view.gd` (strings).

const MURMUR_SEED: u32 = 0x7F07C65;
const VARIANT_ARRAY: u32 = 28;

pub enum Value<'a> {
    Int(i64),
    Float(f64),
    Str(&'a str),
    Array(Vec<Value<'a>>),
}

fn murmur_one_32(mut k: u32, mut seed: u32) -> u32 {
    k = k.wrapping_mul(0xcc9e2d51);
    k = k.rotate_left(15);
    k = k.wrapping_mul(0x1b873593);
    seed ^= k;
    seed = seed.rotate_left(13);
    seed.wrapping_mul(5).wrapping_add(0xe6546b64)
}

fn murmur_one_64(k: u64, seed: u32) -> u32 {
    murmur_one_32((k >> 32) as u32, murmur_one_32(k as u32, seed))
}

fn fmix32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85ebca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2ae35);
    h ^ (h >> 16)
}

/// `hash_one_uint64`: Thomas Wang's 64-bit mix, truncated to 32 bits.
fn hash_one_u64(v: u64) -> u32 {
    let mut v = (!v).wrapping_add(v << 18);
    v ^= v >> 31;
    v = v.wrapping_mul(21);
    v ^= v >> 11;
    v = v.wrapping_add(v << 6);
    v ^= v >> 22;
    v as u32
}

fn djb2(s: &str) -> u32 {
    s.chars().fold(5381u32, |h, c| h.wrapping_shl(5).wrapping_add(h).wrapping_add(c as u32))
}

fn double_bits(d: f64) -> u64 {
    if d == 0.0 {
        0
    } else if d.is_nan() {
        f64::NAN.to_bits()
    } else {
        d.to_bits()
    }
}

pub fn hash(v: &Value) -> u32 {
    match v {
        Value::Int(i) => hash_one_u64(*i as u64),
        Value::Float(f) => murmur_one_64(double_bits(*f), MURMUR_SEED),
        Value::Str(s) => djb2(s),
        Value::Array(a) => {
            let h = a.iter().fold(murmur_one_32(VARIANT_ARRAY, MURMUR_SEED), |h, e| murmur_one_32(hash(e), h));
            fmix32(h)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn djb2_of_empty_is_seed() {
        assert_eq!(hash(&Value::Str("")), 5381);
    }

    #[test]
    fn array_hash_depends_on_order() {
        let a = hash(&Value::Array(vec![Value::Int(1), Value::Int(2)]));
        let b = hash(&Value::Array(vec![Value::Int(2), Value::Int(1)]));
        assert_ne!(a, b);
    }
}

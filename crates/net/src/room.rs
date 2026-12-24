//! Room codes and the Firestore documents a lobby is made of: `rooms/{CODE}` and its `signals`.

use game::cloud::codec::{document, fields_of, int_field, string_field, Config, Field, PROJECT_ID};
use serde_json::{json, Value};

pub const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const EXPIRE_S: f64 = 6.0 * 3600.0;

pub fn new_code(rand: u64) -> String {
    let mut r = rand;
    (0..4)
        .map(|_| {
            let c = ALPHABET[(r % ALPHABET.len() as u64) as usize] as char;
            r /= ALPHABET.len() as u64;
            c
        })
        .collect()
}

pub fn normalise_code(code: &str) -> String {
    code.trim().to_uppercase()
}

pub fn valid_code(code: &str) -> bool {
    code.len() == 4 && code.bytes().all(|b| ALPHABET.contains(&b))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signal {
    pub doc_path: String,
    pub from: String,
    pub to: String,
    pub author: String,
    pub kind: String,
    pub payload: String,
    pub seq: i64,
}

pub fn signal_doc(s: &Signal, now: f64) -> Value {
    let mut doc = document(&[
        ("from", Field::Str(&s.from)),
        ("to", Field::Str(&s.to)),
        ("author", Field::Str(&s.author)),
        ("kind", Field::Str(&s.kind)),
        ("payload", Field::Str(&s.payload)),
        ("seq", Field::Int(s.seq)),
    ]);
    doc["fields"]["expireAt"] = timestamp(now + EXPIRE_S);
    doc
}

pub fn parse_signal(doc: &Value) -> Option<Signal> {
    let f = fields_of(doc);
    let s = |k| string_field(&f, k);
    let name = doc.get("name")?.as_str()?.to_string();
    Some(Signal { doc_path: name, from: s("from"), to: s("to"), author: s("author"), kind: s("kind"), payload: s("payload"), seq: int_field(&f, "seq") })
}

pub fn room_doc(host_peer: &str, uid: &str, now: f64) -> Value {
    let mut doc = document(&[("host", Field::Str(host_peer)), ("host_uid", Field::Str(uid)), ("created", Field::Int(now as i64))]);
    doc["fields"]["open"] = json!({"booleanValue": true});
    doc["fields"]["expireAt"] = timestamp(now + EXPIRE_S);
    doc
}

pub fn room_open(doc: &Value) -> bool {
    fields_of(doc).get("open").and_then(|v| v.get("booleanValue")).and_then(Value::as_bool).unwrap_or(true)
}

pub fn documents_url(cfg: &Config) -> String {
    let base = match &cfg.firestore_emulator {
        Some(h) => format!("http://{h}/v1"),
        None => "https://firestore.googleapis.com/v1".to_string(),
    };
    format!("{base}/projects/{PROJECT_ID}/databases/(default)/documents")
}

pub fn signals_query(me: &str) -> Value {
    json!({"structuredQuery": {
        "from": [{"collectionId": "signals"}],
        "where": {"fieldFilter": {"field": {"fieldPath": "to"}, "op": "EQUAL", "value": {"stringValue": me}}}
    }})
}

pub fn query_docs(reply: &Value) -> Vec<Signal> {
    reply.as_array().into_iter().flatten().filter_map(|r| r.get("document")).filter_map(parse_signal).collect()
}

fn timestamp(unix_s: f64) -> Value {
    let secs = unix_s as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    json!({"timestampValue": format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_four_letters() {
        for r in [0, 1, u64::MAX, 0x1234_5678_9abc_def0, 31 << 15] {
            let code = new_code(r);
            assert!(valid_code(&code), "{code}");
            assert!(code.chars().all(|c| c.is_ascii_uppercase()), "{code}");
        }
        assert_eq!(normalise_code(" abcd "), "ABCD");
        assert!(!valid_code("ABC1") && !valid_code("ABC") && !valid_code("ABCD/"));
    }

    #[test]
    fn the_firestore_rules_accept_every_code_the_game_makes() {
        const DIGITS_IN_CODES_FROM_OLD_BUILDS: &[u8] = b"23456789";
        let rules = include_str!("../../../firestore.rules");
        let (_, rest) = rules.split_once("code.matches('^[").expect("firestore.rules checks the room code");
        let (class, rest) = rest.split_once(']').unwrap();
        assert!(rest.starts_with(&format!("{{{}}}$')", new_code(0).len())), "wrong code length in firestore.rules");
        let accepts = |c: u8| {
            class.as_bytes().chunks(3).any(|range| match range {
                [from, b'-', to] => (*from..=*to).contains(&c),
                _ => panic!("[{class}] in firestore.rules must be made of ranges like A-Z"),
            })
        };
        for c in ALPHABET.iter().chain(DIGITS_IN_CODES_FROM_OLD_BUILDS) {
            assert!(accepts(*c), "firestore.rules refuses {} in a room code", *c as char);
        }
    }

    #[test]
    fn expiry_is_a_utc_timestamp() {
        assert_eq!(timestamp(86_400.0 + 3661.0)["timestampValue"], "1970-01-02T01:01:01Z");
    }

    #[test]
    fn a_room_reads_back_open() {
        assert!(room_open(&room_doc("peer", "uid", 0.0)));
    }
}

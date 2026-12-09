//! A matchbox signaller that swaps WebRTC handshakes through Firestore documents instead of a websocket server.

use crate::room::{self, Signal};
use async_trait::async_trait;
use futures_timer::Delay;
use game::cloud::codec::Config;
use matchbox_socket::{PeerEvent, PeerId, PeerRequest, PeerSignal, Signaller, SignallerBuilder, SignalingError};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const BUSY_MS: f64 = 20_000.0;
const FAST_MS: f64 = 500.0;
const SLOW_MS: f64 = 2_000.0;
const CREATE_TRIES: u32 = 5;

/// What the socket's owner needs back from the signaller: the final room code and the host's peer id.
#[derive(Default, Debug)]
pub struct Shared {
    pub code: String,
    pub host: Option<String>,
}

pub struct FirestoreSignallerBuilder {
    pub cfg: Config,
    pub id_token: String,
    pub uid: String,
    pub me: PeerId,
    pub hosting: bool,
    pub open: Arc<AtomicBool>,
    pub shared: Arc<Mutex<Shared>>,
}

impl std::fmt::Debug for FirestoreSignallerBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FirestoreSignallerBuilder({}, host: {})", self.me, self.hosting)
    }
}

fn user_error(text: &str) -> SignalingError {
    SignalingError::UserImplementationError(text.into())
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl SignallerBuilder for FirestoreSignallerBuilder {
    async fn new_signaller(&self, _attempts: Option<u16>, code: String) -> Result<Box<dyn Signaller>, SignalingError> {
        let docs = room::documents_url(&self.cfg);
        let me = self.me.to_string();
        let mut s = FirestoreSignaller::new(self.cfg.clone(), &self.id_token, &self.uid, self.me, self.hosting, self.open.clone());
        s.queue.push_back(PeerEvent::IdAssigned(self.me));
        if self.hosting {
            let mut code = code;
            for attempt in 0..CREATE_TRIES {
                if attempt > 0 {
                    code = room::new_code(random(&self.uid, attempt as u64));
                }
                let url = format!("{docs}/rooms?documentId={code}");
                let (status, _) = http("POST", &url, &self.id_token, Some(room::room_doc(&me, &self.uid, platform::unix_s()))).await?;
                match status {
                    200..=299 => {
                        s.code = code.clone();
                        *self.shared.lock().unwrap() = Shared { code, host: Some(me) };
                        return Ok(Box::new(s));
                    }
                    409 => continue,
                    _ => return Err(user_error("Couldn't create a lobby")),
                }
            }
            return Err(user_error("Couldn't create a lobby"));
        }
        let (status, doc) = http("GET", &format!("{docs}/rooms/{code}"), &self.id_token, None).await?;
        match status {
            404 => return Err(user_error("No lobby with that code")),
            200..=299 => {}
            _ => return Err(user_error("Couldn't reach that lobby")),
        }
        if !room::room_open(&doc) {
            return Err(user_error("That lobby is in a rally"));
        }
        let host = game::cloud::codec::string_field(&game::cloud::codec::fields_of(&doc), "host");
        let host_id = parse_peer(&host).ok_or_else(|| user_error("No lobby with that code"))?;
        s.code = code.clone();
        s.queue.push_back(PeerEvent::NewPeer(host_id));
        *self.shared.lock().unwrap() = Shared { code, host: Some(host) };
        Ok(Box::new(s))
    }
}

pub struct FirestoreSignaller {
    cfg: Config,
    id_token: String,
    uid: String,
    me: PeerId,
    hosting: bool,
    open: Arc<AtomicBool>,
    code: String,
    queue: VecDeque<PeerEvent>,
    seen: HashSet<String>,
    seq: i64,
    last_signal_ms: f64,
    next_poll_ms: f64,
}

impl FirestoreSignaller {
    fn new(cfg: Config, id_token: &str, uid: &str, me: PeerId, hosting: bool, open: Arc<AtomicBool>) -> FirestoreSignaller {
        FirestoreSignaller {
            cfg,
            id_token: id_token.into(),
            uid: uid.into(),
            me,
            hosting,
            open,
            code: String::new(),
            queue: VecDeque::new(),
            seen: HashSet::new(),
            seq: 0,
            last_signal_ms: platform::now_ms(),
            next_poll_ms: 0.0,
        }
    }

    /// Queues the new signals in send order and returns every doc to delete.
    // matchbox drops `next_message` whenever it sends, so signals are queued here before any delete
    // goes out, and `seen` stops a doc whose delete was lost from being handled twice.
    fn take_batch(&mut self, mut docs: Vec<Signal>) -> Vec<String> {
        docs.sort_by_key(|d| d.seq);
        for d in &docs {
            if !self.seen.insert(d.name.clone()) {
                continue;
            }
            if let (Some(sender), Some(data)) = (parse_peer(&d.from), decode(&d.kind, &d.payload)) {
                self.queue.push_back(PeerEvent::Signal { sender, data });
            }
        }
        docs.into_iter().map(|d| d.name).collect()
    }

    fn room_url(&self) -> String {
        format!("{}/rooms/{}", room::documents_url(&self.cfg), self.code)
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl Signaller for FirestoreSignaller {
    async fn send(&mut self, request: PeerRequest) -> Result<(), SignalingError> {
        let PeerRequest::Signal { receiver, data } = request else { return Ok(()) };
        let (kind, payload) = encode(&data);
        self.seq += 1;
        self.last_signal_ms = platform::now_ms();
        let s = Signal { name: String::new(), from: self.me.to_string(), to: receiver.to_string(), author: self.uid.clone(), kind: kind.into(), payload, seq: self.seq };
        // ponytail: a failed write is dropped; the guest's connect timeout in `Net` reports it.
        let _ = http("POST", &format!("{}/signals", self.room_url()), &self.id_token, Some(room::signal_doc(&s, platform::unix_s()))).await;
        Ok(())
    }

    async fn next_message(&mut self) -> Result<PeerEvent, SignalingError> {
        loop {
            if let Some(e) = self.queue.pop_front() {
                return Ok(e);
            }
            let now = platform::now_ms();
            if now < self.next_poll_ms {
                Delay::new(Duration::from_millis((self.next_poll_ms - now) as u64 + 1)).await;
                continue;
            }
            let busy = now - self.last_signal_ms < BUSY_MS;
            let poll = busy || (self.hosting && self.open.load(Ordering::Relaxed));
            self.next_poll_ms = now + if poll && !busy { SLOW_MS } else { FAST_MS };
            if !poll {
                continue;
            }
            // ponytail: failed polls (offline, token expired after an hour) are skipped and retried.
            let Ok((200..=299, reply)) = http("POST", &format!("{}:runQuery", self.room_url()), &self.id_token, Some(room::signals_query(&self.me.to_string()))).await else { continue };
            let names = self.take_batch(room::query_docs(&reply));
            if !names.is_empty() {
                self.last_signal_ms = platform::now_ms();
            }
            for name in names {
                fire("DELETE", &format!("{}/{name}", docs_root(&self.cfg)), &self.id_token, None);
            }
        }
    }
}

/// Firestore names docs as `projects/.../documents/...`; this is the URL prefix they sit under.
fn docs_root(cfg: &Config) -> String {
    let url = room::documents_url(cfg);
    url[..url.find("/projects/").unwrap_or(url.len())].to_string()
}

pub fn encode(s: &PeerSignal) -> (&'static str, String) {
    match s {
        PeerSignal::Offer(p) => ("offer", p.clone()),
        PeerSignal::Answer(p) => ("answer", p.clone()),
        PeerSignal::IceCandidate(p) => ("ice", p.clone()),
    }
}

pub fn decode(kind: &str, payload: &str) -> Option<PeerSignal> {
    let p = payload.to_string();
    match kind {
        "offer" => Some(PeerSignal::Offer(p)),
        "answer" => Some(PeerSignal::Answer(p)),
        "ice" => Some(PeerSignal::IceCandidate(p)),
        _ => None,
    }
}

pub fn parse_peer(id: &str) -> Option<PeerId> {
    serde_json::from_value(Value::String(id.into())).ok()
}

/// A fresh peer id, unique per player because the uid is mixed in.
pub fn new_peer(uid: &str) -> PeerId {
    let n = ((random(uid, 1) as u128) << 64) | random(uid, 2) as u128;
    parse_peer(&format!("{n:032x}")).expect("32 hex digits are a uuid")
}

/// Unpredictable enough for room codes and peer ids: wall time, a monotonic clock and the uid, hashed.
pub fn random(salt: &str, n: u64) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    (salt, n, platform::unix_s().to_bits(), platform::now_ms().to_bits()).hash(&mut h);
    h.finish()
}

fn headers(id_token: &str) -> Vec<(&'static str, String)> {
    vec![("Content-Type", "application/json".into()), ("Authorization", format!("Bearer {id_token}"))]
}

pub(crate) fn fire(method: &str, url: &str, id_token: &str, body: Option<Value>) -> platform::http::Pending {
    let h = headers(id_token);
    let h: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    platform::http::request(method, url, &h, body.map(|b| b.to_string().into_bytes()))
}

/// One Firestore REST call, awaited by checking the reply every 50 ms; transport failures are an error.
pub(crate) async fn http(method: &str, url: &str, id_token: &str, body: Option<Value>) -> Result<(u16, Value), SignalingError> {
    let pending = fire(method, url, id_token, body);
    loop {
        if let Some(r) = pending.try_take() {
            let r = r.map_err(|_| user_error("Network error"))?;
            return Ok((r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null)));
        }
        Delay::new(Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signaller() -> FirestoreSignaller {
        FirestoreSignaller::new(Config::new(false, "linux", false), "token", "uid-a", new_peer("uid-a"), true, Arc::new(AtomicBool::new(true)))
    }

    fn signal(name: &str, seq: i64, data: &PeerSignal, from: PeerId) -> Signal {
        let (kind, payload) = encode(data);
        Signal { name: name.into(), from: from.to_string(), to: "me".into(), author: "uid-b".into(), kind: kind.into(), payload, seq }
    }

    #[test]
    fn a_signal_survives_the_firestore_round_trip() {
        let from = new_peer("uid-b");
        for data in [PeerSignal::Offer("v=0 sdp".into()), PeerSignal::Answer("v=0 answer".into()), PeerSignal::IceCandidate("{\"candidate\":\"x\"}".into())] {
            let sent = signal("", 3, &data, from);
            let mut doc = room::signal_doc(&sent, 0.0);
            doc["name"] = "projects/p/databases/(default)/documents/rooms/K7Q2/signals/abc".into();
            let back = room::parse_signal(&doc).unwrap();
            assert_eq!(Signal { name: String::new(), ..back.clone() }, sent);
            assert_eq!(decode(&back.kind, &back.payload), Some(data));
            assert_eq!(parse_peer(&back.from), Some(from));
        }
    }

    #[test]
    fn polled_signals_are_queued_before_they_are_deleted() {
        let mut s = signaller();
        let from = new_peer("uid-b");
        let batch = vec![signal("b", 2, &PeerSignal::IceCandidate("c".into()), from), signal("a", 1, &PeerSignal::Offer("o".into()), from)];
        let names = s.take_batch(batch.clone());
        assert_eq!(names, vec!["a", "b"]);
        let queued: Vec<_> = s.queue.iter().cloned().collect();
        assert_eq!(queued, vec![PeerEvent::Signal { sender: from, data: PeerSignal::Offer("o".into()) }, PeerEvent::Signal { sender: from, data: PeerSignal::IceCandidate("c".into()) }]);
        // The deletes were lost and the same docs come back: nothing is handled twice, but they are deleted again.
        assert_eq!(s.take_batch(batch), vec!["a", "b"]);
        assert_eq!(s.queue.len(), 2);
    }

    #[test]
    fn peer_ids_round_trip_through_text() {
        let id = new_peer("uid");
        assert_eq!(parse_peer(&id.to_string()), Some(id));
        assert_ne!(new_peer("uid-a"), new_peer("uid-b"));
    }
}

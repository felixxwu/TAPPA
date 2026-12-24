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
const RESEND_WAIT_MS: u64 = 500;
const RESEND_FOR_MS: f64 = 10_000.0;

#[derive(Default, Debug)]
pub struct Shared {
    pub code: String,
    pub host: Option<String>,
}

#[derive(Clone)]
pub struct Token(Arc<Mutex<String>>);

impl Token {
    pub fn new(id_token: &str) -> Token {
        Token(Arc::new(Mutex::new(id_token.into())))
    }

    pub fn set(&self, id_token: String) {
        *self.0.lock().unwrap() = id_token;
    }
}

pub struct FirestoreSignallerBuilder {
    pub cfg: Config,
    pub token: Token,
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
        let mut s = FirestoreSignaller::new(self.cfg.clone(), self.token.clone(), &self.uid, self.me, self.hosting, self.open.clone());
        s.queue.push_back(PeerEvent::IdAssigned(self.me));
        if self.hosting {
            let mut code = code;
            for attempt in 0..CREATE_TRIES {
                if attempt > 0 {
                    code = room::new_code(random(&self.uid, attempt as u64));
                }
                let url = format!("{docs}/rooms?documentId={code}");
                let (status, _) = http("POST", &url, &self.token, Some(room::room_doc(&me, &self.uid, platform::unix_s()))).await?;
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
        let (status, doc) = http("GET", &format!("{docs}/rooms/{code}"), &self.token, None).await?;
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
    token: Token,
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
    poll_failing: bool,
}

impl FirestoreSignaller {
    fn new(cfg: Config, token: Token, uid: &str, me: PeerId, hosting: bool, open: Arc<AtomicBool>) -> FirestoreSignaller {
        FirestoreSignaller {
            cfg,
            token,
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
            poll_failing: false,
        }
    }

    fn take_batch(&mut self, mut docs: Vec<Signal>) -> Vec<String> {
        docs.sort_by_key(|d| d.seq);
        for d in &docs {
            if !self.seen.insert(d.doc_path.clone()) {
                continue;
            }
            if let (Some(sender), Some(data)) = (parse_peer(&d.from), decode(&d.kind, &d.payload)) {
                self.queue.push_back(PeerEvent::Signal { sender, data });
            }
        }
        docs.into_iter().map(|d| d.doc_path).collect()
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
        let s = Signal { doc_path: String::new(), from: self.me.to_string(), to: receiver.to_string(), author: self.uid.clone(), kind: kind.into(), payload, seq: self.seq };
        let url = format!("{}/signals?documentId={}-{}", self.room_url(), s.from, s.seq);
        let doc = room::signal_doc(&s, platform::unix_s());
        loop {
            let (refused, problem) = match http("POST", &url, &self.token, Some(doc.clone())).await {
                Ok((200..=299 | 409, _)) => return Ok(()),
                Ok((status, _)) => ((400..=499).contains(&status) && status != 429, format!("status {status}")),
                Err(e) => (false, e.to_string()),
            };
            if refused || platform::now_ms() - self.last_signal_ms > RESEND_FOR_MS {
                platform::warn(&format!("lobby: could not send {} to {}: {problem}", s.kind, s.to));
                return Ok(());
            }
            Delay::new(Duration::from_millis(RESEND_WAIT_MS)).await;
        }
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
            let reply = match http("POST", &format!("{}:runQuery", self.room_url()), &self.token, Some(room::signals_query(&self.me.to_string()))).await {
                Ok((200..=299, reply)) => reply,
                failed => {
                    if !self.poll_failing {
                        platform::warn(&format!("lobby: could not check for messages, still trying: {:?}", failed.map(|(status, _)| status)));
                    }
                    self.poll_failing = true;
                    continue;
                }
            };
            self.poll_failing = false;
            let names = self.take_batch(room::query_docs(&reply));
            if !names.is_empty() {
                self.last_signal_ms = platform::now_ms();
            }
            for name in names {
                fire("DELETE", &format!("{}/{name}", docs_root(&self.cfg)), &self.token, None);
            }
        }
    }
}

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

pub fn new_peer(uid: &str) -> PeerId {
    let n = ((random(uid, 1) as u128) << 64) | random(uid, 2) as u128;
    parse_peer(&format!("{n:032x}")).expect("32 hex digits are a uuid")
}

pub fn random(salt: &str, n: u64) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    (salt, n, platform::unix_s().to_bits(), platform::now_ms().to_bits()).hash(&mut h);
    h.finish()
}

fn headers(token: &Token) -> Vec<(&'static str, String)> {
    vec![("Content-Type", "application/json".into()), ("Authorization", format!("Bearer {}", token.0.lock().unwrap()))]
}

pub(crate) fn fire(method: &str, url: &str, token: &Token, body: Option<Value>) -> platform::http::Pending {
    let h = headers(token);
    let h: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    platform::http::request(method, url, &h, body.map(|b| b.to_string().into_bytes()))
}

const REPLY_POLL_MS: u64 = 50;

pub(crate) async fn http(method: &str, url: &str, token: &Token, body: Option<Value>) -> Result<(u16, Value), SignalingError> {
    let pending = fire(method, url, token, body);
    loop {
        if let Some(r) = pending.try_take() {
            let r = r.map_err(|_| user_error("Network error"))?;
            return Ok((r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null)));
        }
        Delay::new(Duration::from_millis(REPLY_POLL_MS)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signaller() -> FirestoreSignaller {
        FirestoreSignaller::new(Config::new(false, "linux", false), Token::new("token"), "uid-a", new_peer("uid-a"), true, Arc::new(AtomicBool::new(true)))
    }

    fn signal(name: &str, seq: i64, data: &PeerSignal, from: PeerId) -> Signal {
        let (kind, payload) = encode(data);
        Signal { doc_path: name.into(), from: from.to_string(), to: "me".into(), author: "uid-b".into(), kind: kind.into(), payload, seq }
    }

    #[test]
    fn a_signal_survives_the_firestore_round_trip() {
        let from = new_peer("uid-b");
        for data in [PeerSignal::Offer("v=0 sdp".into()), PeerSignal::Answer("v=0 answer".into()), PeerSignal::IceCandidate("{\"candidate\":\"x\"}".into())] {
            let sent = signal("", 3, &data, from);
            let mut doc = room::signal_doc(&sent, 0.0);
            doc["name"] = "projects/p/databases/(default)/documents/rooms/K7Q2/signals/abc".into();
            let back = room::parse_signal(&doc).unwrap();
            assert_eq!(Signal { doc_path: String::new(), ..back.clone() }, sent);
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
    }

    #[test]
    fn signals_whose_deletes_were_lost_are_deleted_again_but_handled_once() {
        let mut s = signaller();
        let from = new_peer("uid-b");
        let batch = vec![signal("a", 1, &PeerSignal::Offer("o".into()), from), signal("b", 2, &PeerSignal::IceCandidate("c".into()), from)];
        s.take_batch(batch.clone());
        assert_eq!(s.take_batch(batch), vec!["a", "b"]);
        assert_eq!(s.queue.len(), 2);
    }

    #[test]
    fn peer_ids_round_trip_through_text() {
        let id = new_peer("uid");
        assert_eq!(parse_peer(&id.to_string()), Some(id));
        assert_ne!(new_peer("uid-a"), new_peer("uid-b"));
    }

    fn paths_sent(first_replies: &'static [&'static str]) -> Vec<String> {
        let (address, requests) = crate::tests::fake_firestore(first_replies);
        let mut s = signaller();
        s.cfg.firestore_emulator = Some(address);
        s.code = "K7Q2".into();
        for text in ["first", "second"] {
            let request = PeerRequest::Signal { receiver: new_peer("uid-b"), data: PeerSignal::Offer(text.into()) };
            futures::executor::block_on(s.send(request)).expect("an error here would end the whole lobby");
        }
        let sent = requests.lock().unwrap();
        sent.iter().map(|r| r.path.clone()).collect()
    }

    #[test]
    fn a_signal_the_server_failed_to_store_is_sent_again_under_the_same_name() {
        let paths = paths_sent(&["503 Service Unavailable", "429 Too Many Requests", "200 OK"]);
        assert_eq!(paths.len(), 4);
        assert!(paths[0].contains("/signals?documentId="), "{}", paths[0]);
        assert_eq!((&paths[1], &paths[2]), (&paths[0], &paths[0]));
        assert_ne!(paths[3], paths[0]);
    }

    #[test]
    fn a_signal_the_server_refuses_or_already_has_is_sent_once() {
        assert_eq!(paths_sent(&["403 Forbidden", "409 Conflict"]).len(), 2);
    }
}

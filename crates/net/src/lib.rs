//! Peer-to-peer lobbies: WebRTC data channels (matchbox) whose connection details are swapped through Firestore.

pub mod room;
pub mod signaller;

use matchbox_socket::{PeerState, WebRtcSocket};
use platform::http::Pending;
use signaller::{FirestoreSignallerBuilder, Shared, Token};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const RELIABLE: usize = 0;
const UNRELIABLE: usize = 1;
const CONNECT_TIMEOUT_MS: f64 = 30_000.0;
const REWRITE_WAIT_MS: f64 = 2_000.0;

pub struct FireAuth {
    pub cfg: game::cloud::codec::Config,
    pub token: Token,
    pub uid: String,
}

pub enum NetEvent {
    Ready { code: String, me: String, host: String },
    Joined(String),
    Left(String),
    Message(String, Vec<u8>),
    Failed(String),
}

pub struct Net {
    socket: Option<WebRtcSocket>,
    auth: FireAuth,
    hosting: bool,
    shared: Arc<Mutex<Shared>>,
    end_reason: Arc<Mutex<Option<String>>>,
    open: Arc<AtomicBool>,
    room_open: Option<bool>,
    open_write: Option<(bool, Pending)>,
    rewrite_ms: Option<f64>,
    ready: bool,
    started_ms: f64,
}

impl Net {
    pub fn host(auth: FireAuth) -> Net {
        let code = room::new_code(signaller::random(&auth.uid, 0));
        Net::start(code, auth, true)
    }

    pub fn join(code: &str, auth: FireAuth) -> Net {
        let code = room::normalise_code(code);
        if !room::valid_code(&code) {
            let net = Net::idle(auth, false);
            *net.end_reason.lock().unwrap() = Some("No lobby with that code".into());
            return net;
        }
        Net::start(code, auth, false)
    }

    fn idle(auth: FireAuth, hosting: bool) -> Net {
        Net {
            socket: None,
            auth,
            hosting,
            shared: Arc::default(),
            end_reason: Arc::default(),
            open: Arc::new(AtomicBool::new(true)),
            room_open: Some(true),
            open_write: None,
            rewrite_ms: None,
            ready: false,
            started_ms: platform::now_ms(),
        }
    }

    fn start(code: String, auth: FireAuth, hosting: bool) -> Net {
        let mut net = Net::idle(auth, hosting);
        let builder = FirestoreSignallerBuilder {
            cfg: net.auth.cfg.clone(),
            token: net.auth.token.clone(),
            uid: net.auth.uid.clone(),
            me: signaller::new_peer(&net.auth.uid),
            hosting,
            open: net.open.clone(),
            shared: net.shared.clone(),
        };
        let (socket, run) = WebRtcSocket::builder(code).signaller_builder(Arc::new(builder)).add_reliable_channel().add_unreliable_channel().build();
        let end_reason = net.end_reason.clone();
        let fut = async move {
            let why = match run.await {
                Err(matchbox_socket::Error::ConnectionFailed(matchbox_socket::SignalingError::UserImplementationError(t))) => t,
                _ => "Network error".to_string(),
            };
            *end_reason.lock().unwrap() = Some(why);
        };
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(fut);
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || futures::executor::block_on(fut));
        net.socket = Some(socket);
        net
    }

    pub fn uid(&self) -> &str {
        &self.auth.uid
    }

    pub fn set_token(&self, id_token: String) {
        self.auth.token.set(id_token);
    }

    pub fn poll(&mut self) -> Vec<NetEvent> {
        let mut out = Vec::new();
        if let Some(why) = self.end_reason.lock().unwrap().take() {
            self.socket = None;
            out.push(NetEvent::Failed(why));
            return out;
        }
        let Some(socket) = self.socket.as_mut() else { return out };
        if !self.ready && !self.hosting && platform::now_ms() - self.started_ms > CONNECT_TIMEOUT_MS {
            self.socket = None;
            out.push(NetEvent::Failed("Couldn't reach the host".into()));
            return out;
        }
        let me = socket.id().map(|id| id.to_string());
        let Shared { code, host } = &*self.shared.lock().unwrap();
        let ready = |out: &mut Vec<NetEvent>, me: &str, host: &str| out.push(NetEvent::Ready { code: code.clone(), me: me.into(), host: host.into() });
        if let (false, true, Some(me), Some(host)) = (self.ready, self.hosting, &me, host) {
            ready(&mut out, me, host);
            self.ready = true;
        }
        for (peer, state) in socket.try_update_peers().unwrap_or_default() {
            let peer = peer.to_string();
            match state {
                PeerState::Connected => {
                    if let (false, Some(me), Some(host)) = (self.ready, &me, host) {
                        if *host == peer {
                            ready(&mut out, me, host);
                            self.ready = true;
                        }
                    }
                    out.push(NetEvent::Joined(peer));
                }
                PeerState::Disconnected => out.push(NetEvent::Left(peer)),
            }
        }
        for channel in [RELIABLE, UNRELIABLE] {
            for (peer, bytes) in socket.channel_mut(channel).receive() {
                out.push(NetEvent::Message(peer.to_string(), bytes.to_vec()));
            }
        }
        out
    }

    pub fn send(&mut self, to: &str, reliable: bool, bytes: Vec<u8>) {
        let (Some(socket), Some(peer)) = (self.socket.as_mut(), signaller::parse_peer(to)) else { return };
        let _ = socket.channel_mut(if reliable { RELIABLE } else { UNRELIABLE }).try_send(bytes.into(), peer);
    }

    pub fn set_open(&mut self, open: bool) {
        self.open.store(open, Ordering::Relaxed);
        if !self.hosting || !self.ready {
            return;
        }
        if let Some((written, pending)) = &self.open_write {
            let Some(reply) = pending.try_take() else { return };
            let problem = match reply {
                Ok(r) if (200..=299).contains(&r.status) => None,
                Ok(r) => Some(format!("status {}", r.status)),
                Err(e) => Some(e),
            };
            match problem {
                None => (self.room_open, self.rewrite_ms) = (Some(*written), None),
                Some(problem) => {
                    self.room_open = None;
                    if self.rewrite_ms.replace(platform::now_ms() + REWRITE_WAIT_MS).is_none() {
                        platform::warn(&format!("lobby: could not mark the room open: {written}, still trying: {problem}"));
                    }
                }
            }
            self.open_write = None;
        }
        if self.room_open == Some(open) || self.rewrite_ms.is_some_and(|at| platform::now_ms() < at) {
            return;
        }
        let (url, body) = open_patch(&self.room_url(), open);
        self.open_write = Some((open, signaller::fire("PATCH", &url, &self.auth.token, Some(body))));
    }

    pub fn leave(mut self) {
        if let Some(mut socket) = self.socket.take() {
            socket.close();
        }
        if self.hosting && self.ready {
            signaller::fire("DELETE", &self.room_url(), &self.auth.token, None);
        }
    }

    fn room_url(&self) -> String {
        format!("{}/rooms/{}", room::documents_url(&self.auth.cfg), self.shared.lock().unwrap().code)
    }
}

fn open_patch(room_url: &str, open: bool) -> (String, serde_json::Value) {
    let body = serde_json::json!({"fields": {"open": {"booleanValue": open}}});
    (format!("{room_url}{}", game::cloud::codec::update_mask(&["open"])), body)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::time::Duration;

    pub(crate) struct Request {
        pub method: String,
        pub path: String,
        pub token: String,
    }

    pub(crate) type Requests = Arc<Mutex<Vec<Request>>>;

    pub(crate) fn fake_firestore(first_replies: &'static [&'static str]) -> (String, Requests) {
        let mut first_replies = first_replies.iter().copied();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let requests = Requests::default();
        let log = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let (mut method, mut path, mut token, mut length) = (String::new(), String::new(), String::new(), 0);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 2 {
                    if method.is_empty() {
                        let mut words = line.split(' ').map(String::from);
                        (method, path) = (words.next().unwrap(), words.next().unwrap());
                    } else if let Some((name, value)) = line.split_once(':') {
                        match name.to_ascii_lowercase().as_str() {
                            "authorization" => token = value.trim().trim_start_matches("Bearer ").into(),
                            "content-length" => length = value.trim().parse().unwrap(),
                            _ => {}
                        }
                    }
                    line.clear();
                }
                let _ = reader.read_exact(&mut vec![0; length]);
                log.lock().unwrap().push(Request { method, path, token });
                let status = first_replies.next().unwrap_or("200 OK");
                let _ = write!(reader.get_mut(), "HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]");
            }
        });
        (address, requests)
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let start = platform::now_ms();
        while !done() {
            assert!(platform::now_ms() - start < 20_000.0, "never happened: {what}");
            futures::executor::block_on(futures_timer::Delay::new(Duration::from_millis(10)));
        }
    }

    #[test]
    fn a_host_polls_and_deletes_its_room_with_the_refreshed_token() {
        let (address, requests) = fake_firestore(&[]);
        let mut cfg = game::cloud::codec::Config::new(false, "linux", false);
        cfg.firestore_emulator = Some(address);
        let mut net = Net::host(FireAuth { cfg, token: Token::new("old"), uid: "uid-a".into() });
        wait_for("the room is ready", || net.poll().iter().any(|e| matches!(e, NetEvent::Ready { .. })));
        let sent = |method: &str, token: &str| requests.lock().unwrap().iter().any(|r| r.method == method && r.token == token);
        assert!(sent("POST", "old"));
        net.set_token("new".into());
        wait_for("a poll with the new token", || sent("POST", "new"));
        net.leave();
        wait_for("the room is deleted with the new token", || sent("DELETE", "new"));
    }

    #[test]
    fn a_failed_open_write_is_sent_again_until_it_is_stored_and_then_no_more() {
        let (address, requests) = fake_firestore(&["200 OK", "503 Busy", "503 Busy", "503 Busy"]);
        let mut cfg = game::cloud::codec::Config::new(false, "linux", false);
        cfg.firestore_emulator = Some(address);
        let mut net = Net::host(FireAuth { cfg, token: Token::new("token"), uid: "uid-a".into() });
        let writes = || requests.lock().unwrap().iter().filter(|r| r.method == "PATCH").count();
        net.set_open(false);
        assert_eq!(writes(), 0, "no room to write to yet");
        wait_for("the room is ready", || net.poll().iter().any(|e| matches!(e, NetEvent::Ready { .. })));
        wait_for("the failed write is sent again", || {
            net.set_open(false);
            writes() >= 2
        });
        wait_for("the write is stored", || {
            net.set_open(false);
            net.room_open == Some(false)
        });
        let stored = writes();
        net.set_open(false);
        assert!(net.open_write.is_none(), "nothing left to write");
        wait_for("opening again is written", || {
            net.set_open(true);
            net.room_open == Some(true)
        });
        assert_eq!(writes(), stored + 1);
    }

    #[test]
    fn a_failed_close_may_have_been_stored_so_a_room_open_again_is_written_open() {
        let (address, requests) = fake_firestore(&[]);
        let (busy, _) = fake_firestore(&["503 Busy"]);
        let mut cfg = game::cloud::codec::Config::new(false, "linux", false);
        cfg.firestore_emulator = Some(address);
        let mut net = Net::host(FireAuth { cfg, token: Token::new("token"), uid: "uid-a".into() });
        wait_for("the room is ready", || net.poll().iter().any(|e| matches!(e, NetEvent::Ready { .. })));
        net.open_write = Some((false, signaller::fire("PATCH", &format!("http://{busy}/"), &net.auth.token, None)));
        wait_for("the room is written open", || {
            net.set_open(true);
            requests.lock().unwrap().iter().any(|r| r.method == "PATCH")
        });
    }

    #[test]
    fn open_patch_writes_only_the_open_field() {
        let (url, body) = open_patch("https://db/rooms/ABCD", false);
        assert_eq!(url, "https://db/rooms/ABCD?updateMask.fieldPaths=open");
        assert_eq!(body, serde_json::json!({"fields": {"open": {"booleanValue": false}}}));
    }
}

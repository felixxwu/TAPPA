//! Peer-to-peer lobbies: WebRTC data channels (matchbox) whose connection details are swapped through Firestore.

pub mod room;
pub mod signaller;

use matchbox_socket::{PeerState, WebRtcSocket};
use signaller::{FirestoreSignallerBuilder, Shared};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const RELIABLE: usize = 0;
const UNRELIABLE: usize = 1;
const CONNECT_TIMEOUT_MS: f64 = 30_000.0;

pub struct FireAuth {
    pub cfg: game::cloud::codec::Config,
    pub id_token: String,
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
            ready: false,
            started_ms: platform::now_ms(),
        }
    }

    fn start(code: String, auth: FireAuth, hosting: bool) -> Net {
        let mut net = Net::idle(auth, hosting);
        let builder = FirestoreSignallerBuilder {
            cfg: net.auth.cfg.clone(),
            id_token: net.auth.id_token.clone(),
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
            if !self.open.load(Ordering::Relaxed) {
                let (url, body) = open_patch(&format!("{}/rooms/{}", room::documents_url(&self.auth.cfg), code), false);
                signaller::fire("PATCH", &url, &self.auth.id_token, Some(body));
            }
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

    pub fn set_open(&self, open: bool) {
        if self.open.swap(open, Ordering::Relaxed) == open || !self.hosting || !self.ready {
            return;
        }
        let (url, body) = open_patch(&self.room_url(), open);
        signaller::fire("PATCH", &url, &self.auth.id_token, Some(body));
    }

    pub fn leave(mut self) {
        if let Some(mut socket) = self.socket.take() {
            socket.close();
        }
        if self.hosting && self.ready {
            signaller::fire("DELETE", &self.room_url(), &self.auth.id_token, None);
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
mod tests {
    use super::*;

    #[test]
    fn open_patch_writes_only_the_open_field() {
        let (url, body) = open_patch("https://db/rooms/ABCD", false);
        assert_eq!(url, "https://db/rooms/ABCD?updateMask.fieldPaths=open");
        assert_eq!(body, serde_json::json!({"fields": {"open": {"booleanValue": false}}}));
    }
}

//! Peer-to-peer lobbies: WebRTC data channels (matchbox) whose connection details are swapped through Firestore.

pub mod room;
pub mod signaller;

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
    _socket: Option<matchbox_socket::WebRtcSocket>,
}

impl Net {
    pub fn host(_auth: FireAuth) -> Net {
        todo!()
    }

    pub fn join(_code: &str, _auth: FireAuth) -> Net {
        todo!()
    }

    pub fn poll(&mut self) -> Vec<NetEvent> {
        todo!()
    }

    pub fn send(&mut self, _to: &str, _reliable: bool, _bytes: Vec<u8>) {
        todo!()
    }

    pub fn set_open(&self, _open: bool) {
        todo!()
    }

    pub fn leave(self) {
        todo!()
    }
}

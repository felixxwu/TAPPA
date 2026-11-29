//! Plumbing under the cloud logic: the transport seam, JSON over it with one request in flight, and a tiny executor that polls the async logic once per tick (no threads, no wall clock).

use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

pub type Clock = Rc<Cell<f64>>;
pub const TIMEOUT_SEC: f64 = 20.0;

pub struct Req {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

pub struct Raw {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Returns the reply once it has arrived; `Err` is a transport failure (any HTTP status, even 4xx, is `Ok`).
pub type Poller = Box<dyn FnMut() -> Option<Result<Raw, String>>>;

/// The app implements this over `platform::http::request`; tests use a fake server.
pub trait Transport {
    fn start(&self, req: Req) -> Poller;
}

pub struct Resp {
    pub ok: bool,
    pub status: u16,
    pub json: Value,
    pub error: String,
    pub network: bool,
}

impl Resp {
    fn failure(status: u16, error: String) -> Resp {
        Resp { ok: false, status, json: Value::Null, error, network: true }
    }
}

pub fn json_headers(id_token: &str) -> Vec<(String, String)> {
    let mut h = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !id_token.is_empty() {
        h.push(("Authorization".into(), format!("Bearer {id_token}")));
    }
    h
}

pub fn form_headers() -> Vec<(String, String)> {
    vec![("Content-Type".into(), "application/x-www-form-urlencoded".into())]
}

/// Percent-encodes everything but the unreserved characters, as Godot's `uri_encode`.
pub fn uri_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn uri_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let escaped = if b[i] == b'%' { b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) } else { None };
        out.push(escaped.unwrap_or(b[i]));
        i += if escaped.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn form_encode(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(k, v)| format!("{}={}", uri_encode(k), uri_encode(v))).collect::<Vec<_>>().join("&")
}

pub struct Rest {
    transport: Rc<dyn Transport>,
    clock: Clock,
    busy: Cell<bool>,
}

impl Rest {
    pub fn new(transport: Rc<dyn Transport>, clock: Clock) -> Rest {
        Rest { transport, clock, busy: Cell::new(false) }
    }

    /// Requests go out one at a time; a second caller waits its turn.
    pub async fn request_json(&self, method: &str, url: &str, headers: Vec<(String, String)>, body: Option<String>) -> Resp {
        while self.busy.get() {
            yield_now().await;
        }
        self.busy.set(true);
        let out = self.perform(method, url, headers, body).await;
        self.busy.set(false);
        out
    }

    async fn perform(&self, method: &str, url: &str, headers: Vec<(String, String)>, body: Option<String>) -> Resp {
        let mut poll = self.transport.start(Req { method: method.into(), url: url.into(), headers, body: body.map(String::into_bytes) });
        let started = self.clock.get();
        let raw = loop {
            if let Some(r) = poll() {
                break r;
            }
            if self.clock.get() - started > TIMEOUT_SEC {
                return Resp::failure(0, "transport_timeout".into());
            }
            yield_now().await;
        };
        let Ok(raw) = raw else { return Resp::failure(0, "transport_failed".into()) };
        let json = serde_json::from_slice(&raw.body).unwrap_or(Value::Null);
        let ok = (200..300).contains(&raw.status);
        Resp { ok, status: raw.status, json, error: if ok { String::new() } else { format!("http_{}", raw.status) }, network: false }
    }
}

pub struct YieldNow(bool);

impl Future for YieldNow {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        Poll::Pending
    }
}

/// Resumes on the next tick.
pub fn yield_now() -> YieldNow {
    YieldNow(false)
}

type Task = Pin<Box<dyn Future<Output = ()>>>;

#[derive(Default)]
pub struct Tasks(Vec<Task>);

/// The result slot of a spawned operation; `take` returns it once, after the operation finished.
pub struct Op<T>(Rc<RefCell<Option<T>>>);

impl<T> Op<T> {
    pub fn take(&self) -> Option<T> {
        self.0.borrow_mut().take()
    }
}

impl Tasks {
    pub fn spawn<T: 'static>(&mut self, fut: impl Future<Output = T> + 'static) -> Op<T> {
        let slot = Rc::new(RefCell::new(None));
        let out = slot.clone();
        self.0.push(Box::pin(async move {
            let v = fut.await;
            *out.borrow_mut() = Some(v);
        }));
        Op(slot)
    }

    pub fn poll(&mut self) {
        let mut cx = Context::from_waker(Waker::noop());
        self.0.retain_mut(|t| t.as_mut().poll(&mut cx).is_pending());
    }

    pub fn idle(&self) -> bool {
        self.0.is_empty()
    }
}

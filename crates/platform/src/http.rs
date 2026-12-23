//! Fire-and-poll HTTP: `request` returns at once and the reply is picked up with `try_take` each frame.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

const TIMEOUT_MS: f64 = 20_000.0;

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

pub struct Pending {
    reply: Receiver<Result<Reply, String>>,
    give_up_ms: f64,
}

impl Pending {
    pub fn try_take(&self) -> Option<Result<Reply, String>> {
        match self.reply.try_recv() {
            Ok(reply) => Some(reply),
            Err(TryRecvError::Empty) if crate::now_ms() > self.give_up_ms => Some(Err("no reply in time".into())),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("request ended without a reply".into())),
        }
    }
}

pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<Vec<u8>>) -> Pending {
    request_within(TIMEOUT_MS, method, url, headers, body)
}

fn request_within(timeout_ms: f64, method: &str, url: &str, headers: &[(&str, &str)], body: Option<Vec<u8>>) -> Pending {
    let (tx, rx) = channel();
    let (method, url) = (method.to_string(), url.to_string());
    let headers: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let _ = tx.send(native(timeout_ms, &method, &url, &headers, body));
    });
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let _ = tx.send(web(&method, &url, &headers, body).await);
    });
    Pending { reply: rx, give_up_ms: crate::now_ms() + timeout_ms }
}

#[cfg(not(target_arch = "wasm32"))]
fn native(timeout_ms: f64, method: &str, url: &str, headers: &[(String, String)], body: Option<Vec<u8>>) -> Result<Reply, String> {
    use std::io::Read;
    let mut req = ureq::request(method, url).timeout(std::time::Duration::from_secs_f64(timeout_ms / 1000.0));
    for (k, v) in headers {
        req = req.set(k, v);
    }
    let res = match body {
        Some(b) => req.send_bytes(&b),
        None => req.call(),
    };
    let res = match res {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(e) => return Err(format!("{url}: {e}")),
    };
    let status = res.status();
    let mut body = Vec::new();
    res.into_reader().read_to_end(&mut body).map_err(|e| format!("{url}: {e}"))?;
    Ok(Reply { status, body })
}

#[cfg(target_arch = "wasm32")]
async fn web(method: &str, url: &str, headers: &[(String, String)], body: Option<Vec<u8>>) -> Result<Reply, String> {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    let err = |e: JsValue| format!("{url}: {e:?}");
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    let h = web_sys::Headers::new().map_err(err)?;
    for (k, v) in headers {
        h.set(k, v).map_err(err)?;
    }
    init.set_headers(&h);
    if let Some(b) = body {
        init.set_body(&js_sys::Uint8Array::from(b.as_slice()));
    }
    let window = web_sys::window().ok_or("no window")?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(err)?
        .dyn_into()
        .map_err(|_| "not a Response".to_string())?;
    let buf = JsFuture::from(resp.array_buffer().map_err(err)?).await.map_err(err)?;
    Ok(Reply { status: resp.status(), body: js_sys::Uint8Array::new(&buf).to_vec() })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn serve(status: &str) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        let status = status.to_string();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let n = s.read(&mut buf).unwrap();
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw).to_lowercase();
                let Some(head) = text.find("\r\n\r\n") else { if n == 0 { break } continue };
                let want = text.split("content-length: ").nth(1).and_then(|r| r.split("\r\n").next()).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                if raw.len() >= head + 4 + want || n == 0 {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&raw).to_string();
            let reply = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{req}", req.len());
            s.write_all(reply.as_bytes()).unwrap();
        });
        url
    }

    fn wait(p: &Pending) -> Result<Reply, String> {
        loop {
            if let Some(r) = p.try_take() {
                return r;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn post_sends_method_header_body_and_reads_reply() {
        let r = wait(&request("POST", &serve("200 OK"), &[("X-Test", "1")], Some(b"hello".to_vec()))).unwrap();
        let echoed = String::from_utf8(r.body).unwrap();
        assert_eq!(r.status, 200);
        assert!(echoed.starts_with("POST /"));
        assert!(echoed.to_lowercase().contains("x-test: 1"));
        assert!(echoed.ends_with("hello"));
    }

    #[test]
    fn a_worker_that_dies_without_replying_is_an_error_not_pending_forever() {
        let (tx, rx) = channel::<Result<Reply, String>>();
        drop(tx);
        assert!(Pending { reply: rx, give_up_ms: f64::INFINITY }.try_take().is_some_and(|r| r.is_err()));
    }

    #[test]
    fn a_server_that_accepts_but_never_answers_is_an_error_not_pending_forever() {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", silent.local_addr().unwrap());
        let p = request_within(200.0, "GET", &url, &[], None);
        let asked = std::time::Instant::now();
        while asked.elapsed().as_secs() < 5 {
            if let Some(r) = p.try_take() {
                return assert!(r.is_err());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("still pending after 5 s");
    }

    #[test]
    fn a_reply_that_never_comes_is_given_up_on_but_one_that_came_late_is_still_read() {
        let (tx, rx) = channel();
        let p = Pending { reply: rx, give_up_ms: crate::now_ms() - 1.0 };
        assert!(p.try_take().is_some_and(|r| r.is_err()));
        tx.send(Ok(Reply { status: 200, body: Vec::new() })).unwrap();
        assert!(p.try_take().is_some_and(|r| r.is_ok()));
    }

    #[test]
    fn error_status_is_a_reply_and_dead_host_is_err() {
        assert_eq!(wait(&request("GET", &serve("404 Not Found"), &[], None)).unwrap().status, 404);
        assert!(wait(&request("GET", "http://127.0.0.1:1/", &[], None)).is_err());
    }
}

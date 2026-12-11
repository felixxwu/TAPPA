//! The only crate that knows native from web: a worker pool, async sleep and file loading behind one API.

pub mod audio;
pub mod http;
pub mod storage;

use std::sync::mpsc::{channel, Receiver};

pub mod clipboard;
pub mod input;
pub mod lifecycle;
pub mod memory;
pub mod pads;
pub mod window;
pub mod worker_load;

pub struct Workers;

pub struct Job<T>(Receiver<T>);

impl Workers {
    pub fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Job<T> {
        let (tx, rx) = channel();
        let run = move || {
            let _ = worker_load::timed(|| tx.send(f()));
        };
        #[cfg(target_arch = "wasm32")]
        rayon::spawn(run);
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(run);
        Job(rx)
    }
}

impl<T> Job<T> {
    pub fn try_take(&self) -> Option<T> {
        self.0.try_recv().ok()
    }

    // Polls instead of blocking: the web main thread may not wait on a worker.
    pub async fn join(self) -> T {
        loop {
            if let Ok(v) = self.0.try_recv() {
                return v;
            }
            sleep_ms(1).await;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn sleep_ms(ms: u32) {
    std::thread::sleep(std::time::Duration::from_millis(ms as u64));
}

#[cfg(target_arch = "wasm32")]
pub async fn sleep_ms(ms: u32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .expect("sleep_ms runs on the main thread")
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32)
            .unwrap();
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn load(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

#[cfg(target_arch = "wasm32")]
pub async fn load(path: &str) -> Result<Vec<u8>, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let window = web_sys::window().ok_or("no window")?;
    let resp = JsFuture::from(window.fetch_with_str(path))
        .await
        .map_err(|e| format!("{path}: {e:?}"))?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| "not a Response".to_string())?;
    if !resp.ok() {
        return Err(format!("{path}: HTTP {}", resp.status()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(|e| format!("{e:?}"))?)
        .await
        .map_err(|e| format!("{path}: {e:?}"))?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// Loads every path at once (on web all fetches are in flight together, started in list order) and returns the results in the same order.
pub async fn load_many(paths: &[String]) -> Vec<Result<Vec<u8>, String>> {
    use std::{future::Future, pin::Pin, task::Poll};
    let mut futs: Vec<Pin<Box<dyn Future<Output = Result<Vec<u8>, String>> + '_>>> = paths.iter().map(|p| Box::pin(load(p)) as _).collect();
    let mut out: Vec<Option<Result<Vec<u8>, String>>> = paths.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        for (f, o) in futs.iter_mut().zip(out.iter_mut()) {
            if o.is_none() {
                if let Poll::Ready(r) = f.as_mut().poll(cx) {
                    *o = Some(r);
                }
            }
        }
        if out.iter().all(Option::is_some) { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    out.into_iter().flatten().collect()
}

/// Runs two futures together so their fetches overlap; both results come back once both finish.
pub async fn join2<A: std::future::Future, B: std::future::Future>(a: A, b: B) -> (A::Output, B::Output) {
    use std::{pin::pin, task::Poll};
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut ra, mut rb) = (None, None);
    std::future::poll_fn(|cx| {
        if ra.is_none() {
            if let Poll::Ready(r) = a.as_mut().poll(cx) {
                ra = Some(r);
            }
        }
        if rb.is_none() {
            if let Poll::Ready(r) = b.as_mut().poll(cx) {
                rb = Some(r);
            }
        }
        if ra.is_some() && rb.is_some() { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    (ra.unwrap(), rb.unwrap())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

#[cfg(target_arch = "wasm32")]
pub fn now_ms() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now())
}

/// Tells the web page the game has drawn its first frame, so it can drop its loading screen (calls `window.__gameReady`); does nothing natively or when the page has no such hook.
#[cfg(not(target_arch = "wasm32"))]
pub fn signal_ready() {}

#[cfg(target_arch = "wasm32")]
pub fn signal_ready() {
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else { return };
    if let Ok(f) = js_sys::Reflect::get(&window, &"__gameReady".into()) {
        if let Some(f) = f.dyn_ref::<js_sys::Function>() {
            let _ = f.call0(&window);
        }
    }
}

/// Resolves on the next screen refresh on web; natively frames aren't paced, so it returns at once.
#[cfg(not(target_arch = "wasm32"))]
pub async fn next_frame() {}

#[cfg(target_arch = "wasm32")]
pub async fn next_frame() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = web_sys::window().expect("next_frame runs on the main thread").request_animation_frame(&resolve);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn post(url: &str, _body: String) -> Result<(), String> {
    Err(format!("{url}: native builds write files instead of posting"))
}

#[cfg(target_arch = "wasm32")]
pub async fn post(url: &str, body: String) -> Result<(), String> {
    use wasm_bindgen::{JsCast, JsValue};
    let init = js_sys::Object::new();
    for (k, v) in [("method", "POST"), ("body", body.as_str())] {
        js_sys::Reflect::set(&init, &JsValue::from_str(k), &JsValue::from_str(v)).map_err(|e| format!("{e:?}"))?;
    }
    let init: web_sys::RequestInit = init.unchecked_into();
    let window = web_sys::window().ok_or("no window")?;
    wasm_bindgen_futures::JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map(|_| ())
        .map_err(|e| format!("{url}: {e:?}"))
}

/// UTC wall time as `YYYY-MM-DDTHH:MM:SS`, the form the Godot reports use.
/// Wall-clock seconds since 1970, for things that carry on while the game is closed.
#[cfg(target_arch = "wasm32")]
pub fn unix_s() -> f64 {
    js_sys::Date::now() / 1000.0
}

#[cfg(not(target_arch = "wasm32"))]
pub fn unix_s() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

#[cfg(target_arch = "wasm32")]
pub fn iso_now() -> String {
    String::from(js_sys::Date::new_0().to_iso_string()).split('.').next().unwrap_or("").to_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn iso_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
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
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

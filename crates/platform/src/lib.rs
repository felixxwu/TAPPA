//! The only crate that knows native from web: a worker pool, async sleep and file loading behind one API.

pub mod audio;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
mod audio_device;
pub mod http;
pub mod storage;

use std::sync::mpsc::{channel, Receiver, TryRecvError};

pub mod clipboard;
pub mod dinput;
pub mod dualshock;
pub mod ffb;
pub mod input;
pub mod lifecycle;
pub mod memory;
pub mod pads;
pub mod pictures;
pub mod soft_keyboard;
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
    pub fn try_take(&self) -> Option<Result<T, String>> {
        match self.0.try_recv() {
            Ok(v) => Some(Ok(v)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("worker ended without a result".into())),
        }
    }

    pub async fn join(self) -> T {
        loop {
            match self.0.try_recv() {
                Ok(v) => return v,
                Err(TryRecvError::Disconnected) => panic!("worker ended without a result"),
                Err(TryRecvError::Empty) => sleep_ms(1).await,
            }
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
    once_at_a_time(path, || retrying(|| fetch(path))).await
}

#[cfg(target_arch = "wasm32")]
async fn fetch(path: &str) -> Result<Vec<u8>, FetchError> {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    let dropped = |e: JsValue| FetchError::Dropped(format!("{path}: {e:?}"));
    let window = web_sys::window().ok_or_else(|| FetchError::Refused("no window".into()))?;
    let resp = JsFuture::from(window.fetch_with_str(path)).await.map_err(dropped)?.unchecked_into::<web_sys::Response>();
    if !resp.ok() {
        return Err(FetchError::from_status(path, resp.status()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(dropped)?).await.map_err(dropped)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

#[cfg(any(target_arch = "wasm32", test))]
const RETRY_WAITS_MS: [u32; 2] = [250, 1000];

#[cfg(any(target_arch = "wasm32", test))]
enum FetchError {
    Dropped(String),
    Refused(String),
}

#[cfg(any(target_arch = "wasm32", test))]
impl FetchError {
    fn from_status(path: &str, status: u16) -> FetchError {
        let message = format!("{path}: HTTP {status}");
        match status {
            408 | 429 | 500.. => FetchError::Dropped(message),
            _ => FetchError::Refused(message),
        }
    }
}

#[cfg(any(target_arch = "wasm32", test))]
async fn retrying<T, F: std::future::Future<Output = Result<T, FetchError>>>(fetch: impl Fn() -> F) -> Result<T, String> {
    let mut waits = RETRY_WAITS_MS.into_iter();
    loop {
        match (fetch().await, waits.next()) {
            (Ok(loaded), _) => return Ok(loaded),
            (Err(FetchError::Dropped(_)), Some(wait)) => sleep_ms(wait).await,
            (Err(FetchError::Dropped(e) | FetchError::Refused(e)), _) => return Err(e),
        }
    }
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(Default)]
struct Flight {
    over: bool,
    loaded: Option<Result<Vec<u8>, String>>,
    waiting: Vec<std::task::Waker>,
}

#[cfg(any(target_arch = "wasm32", test))]
type SharedFlight = std::sync::Arc<std::sync::Mutex<Flight>>;

#[cfg(any(target_arch = "wasm32", test))]
static IN_FLIGHT: std::sync::Mutex<std::collections::BTreeMap<String, SharedFlight>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(any(target_arch = "wasm32", test))]
struct Lead<'a>(&'a str, SharedFlight);

#[cfg(any(target_arch = "wasm32", test))]
impl Drop for Lead<'_> {
    fn drop(&mut self) {
        let mut in_flight = IN_FLIGHT.lock().unwrap();
        if in_flight.get(self.0).is_some_and(|f| std::sync::Arc::ptr_eq(f, &self.1)) {
            in_flight.remove(self.0);
        }
        let mut flight = self.1.lock().unwrap();
        flight.over = true;
        flight.waiting.drain(..).for_each(std::task::Waker::wake);
    }
}

#[cfg(any(target_arch = "wasm32", test))]
async fn once_at_a_time<F: std::future::Future<Output = Result<Vec<u8>, String>>>(path: &str, fetch: impl FnOnce() -> F) -> Result<Vec<u8>, String> {
    use std::task::Poll;
    loop {
        let other = IN_FLIGHT.lock().unwrap().get(path).cloned();
        let Some(other) = other else { break };
        let loaded = std::future::poll_fn(|cx| {
            let mut flight = other.lock().unwrap();
            if flight.over {
                return Poll::Ready(flight.loaded.clone());
            }
            flight.waiting.push(cx.waker().clone());
            Poll::Pending
        })
        .await;
        if let Some(loaded) = loaded {
            return loaded;
        }
    }
    let lead = Lead(path, Default::default());
    IN_FLIGHT.lock().unwrap().insert(path.to_string(), lead.1.clone());
    let loaded = fetch().await;
    IN_FLIGHT.lock().unwrap().remove(path);
    if std::sync::Arc::strong_count(&lead.1) > 1 {
        lead.1.lock().unwrap().loaded = Some(loaded.clone());
    }
    loaded
}

static SHARED_LOADS: std::sync::Mutex<Option<std::collections::HashMap<String, std::sync::Arc<Vec<u8>>>>> = std::sync::Mutex::new(None);

#[must_use]
pub struct SharedLoads(());

pub fn share_loads() -> SharedLoads {
    *SHARED_LOADS.lock().unwrap() = Some(Default::default());
    SharedLoads(())
}

impl Drop for SharedLoads {
    fn drop(&mut self) {
        *SHARED_LOADS.lock().unwrap() = None;
    }
}

pub async fn load_many(paths: &[String]) -> Vec<Result<Vec<u8>, String>> {
    let known: Vec<Option<std::sync::Arc<Vec<u8>>>> = {
        let cache = SHARED_LOADS.lock().unwrap();
        paths.iter().map(|p| cache.as_ref().and_then(|c| c.get(p).cloned())).collect()
    };
    let missing: Vec<String> = paths.iter().zip(&known).filter(|(_, k)| k.is_none()).map(|(p, _)| p.clone()).collect();
    let mut fresh = load_many_fresh(&missing).await.into_iter();
    let mut out = Vec::with_capacity(paths.len());
    for (path, hit) in paths.iter().zip(known) {
        match hit {
            Some(bytes) => out.push(Ok(bytes.as_ref().clone())),
            None => {
                let loaded = fresh.next().expect("one result per path");
                if let (Ok(bytes), Some(cache)) = (&loaded, SHARED_LOADS.lock().unwrap().as_mut()) {
                    cache.insert(path.clone(), std::sync::Arc::new(bytes.clone()));
                }
                out.push(loaded);
            }
        }
    }
    out
}

async fn load_many_fresh(paths: &[String]) -> Vec<Result<Vec<u8>, String>> {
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

#[cfg(not(target_arch = "wasm32"))]
pub fn warn(message: &str) {
    eprintln!("{message}");
}

#[cfg(target_arch = "wasm32")]
pub fn warn(message: &str) {
    web_sys::console::warn_1(&message.into());
}

pub fn signal_ready() {
    call_page("__gameReady", "");
}

pub fn show_graphics_lost(message: &str) {
    call_page("__graphicsLost", message);
}

#[cfg(not(target_arch = "wasm32"))]
fn call_page(_hook: &str, _text: &str) {}

#[cfg(target_arch = "wasm32")]
fn call_page(hook: &str, text: &str) {
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else { return };
    if let Ok(f) = js_sys::Reflect::get(&window, &hook.into()) {
        if let Some(f) = f.dyn_ref::<js_sys::Function>() {
            let _ = f.call1(&window, &text.into());
        }
    }
}

static GRAPHICS_LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_graphics_lost() {
    GRAPHICS_LOST.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn graphics_lost() -> bool {
    GRAPHICS_LOST.load(std::sync::atomic::Ordering::Relaxed)
}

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
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(|e| format!("{url}: {e:?}"))?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| "not a Response".to_string())?;
    if !resp.ok() {
        return Err(format!("{url}: HTTP {}", resp.status()));
    }
    Ok(())
}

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

#[cfg(test)]
mod share_tests {
    use super::*;

    pub fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
        let mut f = std::pin::pin!(f);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    #[test]
    fn a_shared_load_survives_the_file_going_away_until_sharing_ends() {
        let path = std::env::temp_dir().join(format!("tappa_share_{}.bin", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let p = vec![path.to_string_lossy().to_string()];
        let sharing = share_loads();
        assert_eq!(block_on(load_many(&p))[0].as_ref().unwrap(), b"abc");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(block_on(load_many(&p))[0].as_ref().unwrap(), b"abc");
        assert!(block_on(load_many(&["definitely/missing/file.bin".to_string()]))[0].is_err());
        drop(sharing);
        assert!(block_on(load_many(&p))[0].is_err());
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    fn fetch_replying(replies: &[Option<u16>]) -> (Result<(), String>, usize) {
        let asked = std::cell::Cell::new(0);
        let result = share_tests::block_on(retrying(|| {
            let reply = replies[asked.get()];
            asked.set(asked.get() + 1);
            async move {
                match reply {
                    Some(200) => Ok(()),
                    Some(status) => Err(FetchError::from_status("car.tapn", status)),
                    None => Err(FetchError::Dropped("car.tapn: connection lost".into())),
                }
            }
        }));
        (result, asked.get())
    }

    #[test]
    fn a_download_that_drops_or_meets_a_busy_server_is_asked_for_again() {
        assert_eq!(fetch_replying(&[None, Some(503), Some(200)]), (Ok(()), 3));
    }

    #[test]
    fn a_download_that_keeps_failing_gives_up_with_the_last_error() {
        assert_eq!(fetch_replying(&[None; 3]), (Err("car.tapn: connection lost".into()), 3));
    }

    #[test]
    fn a_file_the_server_does_not_have_is_asked_for_once() {
        assert_eq!(fetch_replying(&[Some(404)]), (Err("car.tapn: HTTP 404".into()), 1));
    }
}

#[cfg(test)]
mod flight_tests {
    use super::*;
    use share_tests::block_on;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::{cell::Cell, future::Future, sync::Arc, task::Context, task::Poll, task::Wake};

    #[derive(Default)]
    struct Woken(AtomicBool);

    impl Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    async fn slow(asked: &Cell<usize>, reply: Result<u8, &str>) -> Result<Vec<u8>, String> {
        asked.set(asked.get() + 1);
        let mut waited = false;
        std::future::poll_fn(|cx| {
            if std::mem::replace(&mut waited, true) {
                return Poll::Ready(());
            }
            cx.waker().wake_by_ref();
            Poll::Pending
        })
        .await;
        reply.map(|b| vec![b]).map_err(String::from)
    }

    #[test]
    fn a_file_asked_for_while_it_is_loading_is_downloaded_once() {
        let asked = Cell::new(0);
        let ask = || once_at_a_time("car", || slow(&asked, Ok(7)));
        assert_eq!(block_on(join2(ask(), ask())), (Ok(vec![7]), Ok(vec![7])));
        assert_eq!(asked.get(), 1);
        assert_eq!(block_on(ask()), Ok(vec![7]));
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn a_failed_download_is_told_to_everyone_waiting_and_asked_for_again_later() {
        let asked = Cell::new(0);
        let ask = || once_at_a_time("tree", || slow(&asked, Err("gone")));
        let woken = [(); 2].map(|_| Arc::new(Woken::default()));
        let wakers = woken.clone().map(std::task::Waker::from);
        let mut lead = std::pin::pin!(ask());
        let mut others = [Box::pin(ask()), Box::pin(ask())];
        assert!(lead.as_mut().poll(&mut Context::from_waker(std::task::Waker::noop())).is_pending());
        for (other, waker) in others.iter_mut().zip(&wakers) {
            assert!(other.as_mut().poll(&mut Context::from_waker(waker)).is_pending());
        }
        assert_eq!(block_on(lead), Err("gone".to_string()));
        for ((other, waker), woken) in others.iter_mut().zip(&wakers).zip(&woken) {
            assert!(woken.0.load(Ordering::SeqCst));
            assert_eq!(other.as_mut().poll(&mut Context::from_waker(waker)), Poll::Ready(Err("gone".to_string())));
        }
        assert_eq!(asked.get(), 1);
        assert!(block_on(ask()).is_err());
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn a_load_given_up_on_wakes_whoever_was_waiting_to_download_it() {
        let asked = Cell::new(0);
        let ask = || once_at_a_time("sky", || slow(&asked, Ok(7)));
        let woken = Arc::new(Woken::default());
        let waker = std::task::Waker::from(woken.clone());
        let mut first = Box::pin(ask());
        let mut second = std::pin::pin!(ask());
        assert!(first.as_mut().poll(&mut Context::from_waker(std::task::Waker::noop())).is_pending());
        assert!(second.as_mut().poll(&mut Context::from_waker(&waker)).is_pending());
        assert!(!woken.0.load(Ordering::SeqCst));
        drop(first);
        assert!(woken.0.load(Ordering::SeqCst));
        assert_eq!(block_on(second), Ok(vec![7]));
        assert_eq!(asked.get(), 2);
    }
}

#[cfg(test)]
mod join_tests {
    use super::*;

    #[test]
    fn polling_a_worker_that_panicked_reports_an_error_instead_of_pending_forever() {
        let job: Job<u32> = Workers::spawn(|| panic!("worker failed"));
        let mut reply = None;
        for _ in 0..5000 {
            reply = job.try_take();
            if reply.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(matches!(&reply, Some(Err(e)) if e.contains("worker ended without a result")), "{reply:?}");
    }

    #[test]
    #[should_panic(expected = "worker ended without a result")]
    fn joining_a_worker_that_panicked_fails_instead_of_waiting_forever() {
        use std::future::Future;
        let job: Job<u32> = Workers::spawn(|| panic!("worker failed"));
        let mut f = std::pin::pin!(job.join());
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(_) = f.as_mut().poll(&mut cx) {
                unreachable!("join returned a value for a worker that panicked");
            }
        }
    }
}

//! How long each worker has been working, for the P overlay: web has a small fixed pool, native a thread per job, all counted together.

use std::sync::atomic::{AtomicU32, Ordering};

/// The most workers the web page starts (`web/game/index.html`).
pub const MAX: usize = 4;

static BUSY_US: [AtomicU32; MAX] = [const { AtomicU32::new(0) }; MAX];

/// Runs `work` and adds its time to this worker's total; a long job counts all at once when it ends.
pub fn timed<T>(work: impl FnOnce() -> T) -> T {
    let at = clock_ms();
    let out = work();
    BUSY_US[index() % MAX].fetch_add(((clock_ms() - at) * 1000.0) as u32, Ordering::Relaxed);
    out
}

/// Milliseconds each worker has worked since the last call, and how many workers there are.
pub fn take() -> ([f32; MAX], usize) {
    (std::array::from_fn(|i| BUSY_US[i].swap(0, Ordering::Relaxed) as f32 / 1000.0), count().min(MAX))
}

#[cfg(target_arch = "wasm32")]
fn index() -> usize {
    rayon::current_thread_index().unwrap_or(0)
}

#[cfg(target_arch = "wasm32")]
fn count() -> usize {
    rayon::current_num_threads()
}

#[cfg(not(target_arch = "wasm32"))]
fn index() -> usize {
    0
}

#[cfg(not(target_arch = "wasm32"))]
fn count() -> usize {
    1
}

// `now_ms` asks the window, which a web worker doesn't have.
#[cfg(target_arch = "wasm32")]
fn clock_ms() -> f64 {
    #[wasm_bindgen::prelude::wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = performance, js_name = now)]
        fn now() -> f64;
    }
    now()
}

#[cfg(not(target_arch = "wasm32"))]
fn clock_ms() -> f64 {
    crate::now_ms()
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_spent_working_is_reported_once() {
        super::timed(|| std::thread::sleep(std::time::Duration::from_millis(5)));
        assert!(super::take().0[0] >= 4.0);
        assert_eq!(super::take().0[0], 0.0);
    }
}

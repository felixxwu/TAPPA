//! How long each worker has been working, for the P overlay: web has a small fixed pool, native a thread per job, all counted together.

use std::sync::{Mutex, PoisonError};

pub const MAX: usize = 4;

static LOADS: [Mutex<Load>; MAX] = [const { Mutex::new(Load::IDLE) }; MAX];

struct Load {
    running: u32,
    counted_to_ms: f64,
    busy_ms: f64,
}

impl Load {
    const IDLE: Load = Load { running: 0, counted_to_ms: 0.0, busy_ms: 0.0 };

    fn count_to(&mut self, now_ms: f64) {
        self.busy_ms += self.running as f64 * (now_ms - self.counted_to_ms).max(0.0);
        self.counted_to_ms = self.counted_to_ms.max(now_ms);
    }

    fn start(&mut self, now_ms: f64) {
        self.count_to(now_ms);
        self.running += 1;
    }

    fn end(&mut self, now_ms: f64) {
        self.count_to(now_ms);
        self.running -= 1;
    }

    fn take(&mut self, now_ms: f64) -> f32 {
        self.count_to(now_ms);
        std::mem::take(&mut self.busy_ms) as f32
    }
}

struct Running<'a>(&'a Mutex<Load>);

impl<'a> Running<'a> {
    fn start(load: &'a Mutex<Load>) -> Self {
        load.lock().unwrap_or_else(PoisonError::into_inner).start(clock_ms());
        Running(load)
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).end(clock_ms());
    }
}

pub fn timed<T>(work: impl FnOnce() -> T) -> T {
    let _running = Running::start(&LOADS[index() % MAX]);
    work()
}

pub fn take() -> ([f32; MAX], usize) {
    let now_ms = clock_ms();
    (std::array::from_fn(|i| LOADS[i].try_lock().map_or(0.0, |mut load| load.take(now_ms))), count().min(MAX))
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

#[cfg(target_arch = "wasm32")]
pub(crate) fn clock_ms() -> f64 {
    #[wasm_bindgen::prelude::wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = performance, js_name = now)]
        fn now() -> f64;
        #[wasm_bindgen(thread_local_v2, js_namespace = performance, js_name = timeOrigin)]
        static TIME_ORIGIN: f64;
    }
    TIME_ORIGIN.with(|origin| origin + now())
}

#[cfg(not(target_arch = "wasm32"))]
fn clock_ms() -> f64 {
    crate::now_ms()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_longer_than_a_frame_is_counted_in_every_frame_it_runs_through() {
        let mut load = Load::IDLE;
        load.start(1000.0);
        assert_eq!(load.take(1016.0), 16.0);
        assert_eq!(load.take(1032.0), 16.0);
        load.end(1036.0);
        assert_eq!(load.take(1048.0), 4.0);
        assert_eq!(load.take(1064.0), 0.0);
    }

    #[test]
    fn jobs_running_side_by_side_add_up() {
        let mut load = Load::IDLE;
        load.start(0.0);
        load.start(4.0);
        load.end(6.0);
        assert_eq!(load.take(10.0), 12.0);
    }

    #[test]
    fn a_worker_clock_slightly_behind_the_main_one_never_counts_time_twice() {
        let mut load = Load::IDLE;
        load.start(0.0);
        assert_eq!(load.take(10.0), 10.0);
        load.end(9.5);
        assert_eq!(load.take(20.0), 0.0);
    }

    #[test]
    fn a_job_that_panics_stops_counting() {
        let load = Mutex::new(Load::IDLE);
        let job = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _running = Running::start(&load);
            panic!("the job failed");
        }));
        assert!(job.is_err());
        assert_eq!(load.lock().unwrap_or_else(PoisonError::into_inner).running, 0);
    }
}

//! Stand-ins for the few WASI calls the wasi-sdk libc/libc++ archives import, so the module needs no WASI host.

const ENOSYS: i32 = 52;

#[no_mangle]
pub extern "C" fn __imported_wasi_snapshot_preview1_fd_write(_: i32, _: i32, _: i32, _: i32) -> i32 {
    ENOSYS
}

#[no_mangle]
pub extern "C" fn __imported_wasi_snapshot_preview1_fd_seek(_: i32, _: i64, _: i32, _: i32) -> i32 {
    ENOSYS
}

#[no_mangle]
pub extern "C" fn __imported_wasi_snapshot_preview1_fd_close(_: i32) -> i32 {
    ENOSYS
}

#[no_mangle]
pub extern "C" fn __imported_wasi_snapshot_preview1_clock_time_get(_: i32, _: i64, _: i32) -> i32 {
    ENOSYS
}

#[no_mangle]
pub extern "C" fn __imported_wasi_snapshot_preview1_sched_yield() -> i32 {
    0
}

// wasm-ld wraps every export in __wasm_call_ctors/__wasm_call_dtors; the dtors path calls through
// the function table before the module is set up. A browser module never exits, so nothing needs running.
// These replace the whole of libc's atexit.c, so that archive member is never linked (no duplicates).
#[no_mangle]
pub extern "C" fn __funcs_on_exit() {}

#[no_mangle]
pub extern "C" fn __cxa_finalize(_: *mut u8) {}

#[no_mangle]
pub extern "C" fn __cxa_atexit(_: *mut u8, _: *mut u8, _: *mut u8) -> i32 {
    0
}

#[no_mangle]
pub extern "C" fn atexit(_: *mut u8) -> i32 {
    0
}

// With --entry=_initialize wasm-ld treats the module as a reactor and stops wrapping every export in
// __wasm_call_ctors/__wasm_call_dtors (which re-ran C++ static constructors on every call, in every worker).
#[no_mangle]
pub extern "C" fn _initialize() {}

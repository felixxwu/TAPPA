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

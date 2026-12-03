//! How much memory the game is using, asked of each operating system; on web it is the game's wasm memory, which never shrinks.

/// Bytes in use now, or `None` if the system won't say.
pub fn used_bytes() -> Option<u64> {
    imp::used_bytes()
}

#[cfg(target_arch = "wasm32")]
mod imp {
    pub fn used_bytes() -> Option<u64> {
        Some(core::arch::wasm32::memory_size(0) as u64 * 65536)
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod imp {
    const TASK_VM_INFO: u32 = 22;
    const PHYS_FOOTPRINT: usize = 18;

    extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: u32, out: *mut i32, count: *mut u32) -> i32;
    }

    /// The footprint Activity Monitor shows and iOS limits apps by.
    pub fn used_bytes() -> Option<u64> {
        let mut info = [0u64; 64];
        let mut count = (info.len() * 2) as u32;
        let ok = unsafe { task_info(mach_task_self_, TASK_VM_INFO, info.as_mut_ptr().cast(), &mut count) } == 0;
        (ok && count as usize > PHYS_FOOTPRINT * 2).then_some(info[PHYS_FOOTPRINT])
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod imp {
    pub fn used_bytes() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.split_whitespace().next()?;
        Some(kb.parse::<u64>().ok()? * 1024)
    }
}

#[cfg(target_os = "windows")]
mod imp {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        rest: [usize; 6],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, out: *mut Counters, size: u32) -> i32;
    }

    pub fn used_bytes() -> Option<u64> {
        let size = std::mem::size_of::<Counters>() as u32;
        let mut c = Counters { size, ..Counters::default() };
        (unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) } != 0).then_some(c.working_set as u64)
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "macos", target_os = "ios", target_os = "linux", target_os = "android", target_os = "windows")))]
mod imp {
    pub fn used_bytes() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_running_process_uses_memory_and_holding_more_raises_it() {
        let before = super::used_bytes().unwrap();
        let held = std::hint::black_box(vec![1u8; 64 << 20]);
        let after = super::used_bytes().unwrap();
        assert!(before > 0 && after > before + (32 << 20), "{before} -> {after} holding {}", held.len());
    }
}

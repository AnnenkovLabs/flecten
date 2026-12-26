//! Processor time and free memory, from the system.

/// Processor time of all cores since the start of the system.
#[derive(Clone, Copy, Default)]
pub(super) struct Ticks {
    pub(super) idle: u64,
    pub(super) total: u64,
}

#[cfg(target_os = "linux")]
pub(super) fn cpu_ticks() -> Ticks {
    let text = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    let line = text.lines().next().unwrap_or_default();
    let field: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|value| value.parse().ok())
        .collect();
    let at = |index: usize| field.get(index).copied().unwrap_or(0);
    // user, nice, system, idle, iowait, irq
    Ticks {
        idle: at(3),
        total: at(0) + at(1) + at(2) + at(3) + at(5),
    }
}

/// Free share of the memory.
#[cfg(target_os = "linux")]
pub(super) fn free_memory() -> f64 {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let value = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.split_whitespace().next()?.parse::<f64>().ok())
    };
    match (value("MemAvailable:"), value("MemTotal:")) {
        (Some(free), Some(total)) if total > 0.0 => free / total,
        _ => 0.0,
    }
}

#[cfg(target_os = "macos")]
mod mach {
    unsafe extern "C" {
        pub fn mach_host_self() -> u32;
        pub fn host_statistics(host: u32, flavor: i32, info: *mut u32, count: *mut u32) -> i32;
    }
}

#[cfg(target_os = "macos")]
pub(super) fn cpu_ticks() -> Ticks {
    const HOST_CPU_LOAD_INFO: i32 = 3;
    // user, system, idle, nice
    let mut info = [0_u32; 4];
    let mut count = 4;
    // SAFETY: the buffer holds the `count` integers the kernel writes.
    let status = unsafe {
        mach::host_statistics(
            mach::mach_host_self(),
            HOST_CPU_LOAD_INFO,
            info.as_mut_ptr(),
            &mut count,
        )
    };
    if status != 0 {
        return Ticks::default();
    }
    Ticks {
        idle: u64::from(info[2]),
        total: info.iter().map(|value| u64::from(*value)).sum(),
    }
}

#[cfg(target_os = "macos")]
pub(super) fn free_memory() -> f64 {
    const HOST_VM_INFO: i32 = 2;
    let mut info = [0_u32; 15];
    let mut count = 15;
    // SAFETY: the buffer holds the `count` integers the kernel writes.
    let status = unsafe {
        mach::host_statistics(
            mach::mach_host_self(),
            HOST_VM_INFO,
            info.as_mut_ptr(),
            &mut count,
        )
    };
    // SAFETY: sysconf only reads system values.
    let pages = unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) };
    if status != 0 || pages <= 0 {
        return 0.0;
    }
    f64::from(info[0]) / pages as f64
}

#[cfg(windows)]
mod win {
    #[repr(C)]
    pub struct MemoryStatus {
        pub length: u32,
        pub load: u32,
        pub total: u64,
        pub available: u64,
        pub rest: [u64; 5],
    }

    unsafe extern "system" {
        pub fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        pub fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
}

#[cfg(windows)]
pub(super) fn cpu_ticks() -> Ticks {
    let (mut idle, mut kernel, mut user) = (0, 0, 0);
    // SAFETY: a FILETIME is two 32 bit halves, low first, which is a u64 here.
    if unsafe { win::GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return Ticks::default();
    }
    // Kernel time includes the idle time.
    Ticks {
        idle,
        total: kernel + user,
    }
}

#[cfg(windows)]
pub(super) fn free_memory() -> f64 {
    let mut status = win::MemoryStatus {
        length: std::mem::size_of::<win::MemoryStatus>() as u32,
        load: 0,
        total: 0,
        available: 0,
        rest: [0; 5],
    };
    // SAFETY: the length names the size of the structure.
    if unsafe { win::GlobalMemoryStatusEx(&mut status) } == 0 || status.total == 0 {
        return 0.0;
    }
    status.available as f64 / status.total as f64
}

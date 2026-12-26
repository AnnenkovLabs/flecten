#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin};

use crate::BoxFuture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liveness {
    Alive,
    /// It exists and belongs to another user.
    Foreign,
    Dead,
}

/// Whether a process with this id runs. A zombie is dead. An
/// `expected_start` that differs means that the id was given to another process.
pub fn liveness(pid: u32, expected_start: Option<&str>) -> Liveness {
    let state = exists(pid);
    if state == Liveness::Dead || is_zombie(pid) {
        return Liveness::Dead;
    }
    match (expected_start, start_time(pid)) {
        (Some(expected), Some(start)) if expected != start => Liveness::Dead,
        _ => state,
    }
}

/// When the process started, in the units of the system: clock ticks of `/proc/<pid>/stat` on
/// Linux, microseconds on macOS, 100 ns on Windows. It is only good for a comparison.
#[cfg(target_os = "linux")]
pub fn start_time(pid: u32) -> Option<String> {
    process_stat(pid).map(|(_, start)| start)
}

/// The path of the program that a process runs.
#[cfg(target_os = "linux")]
pub fn program(pid: u32) -> Option<PathBuf> {
    let path = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    // Linux marks a program whose file an update has replaced.
    let kept = path
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"))
        .map(PathBuf::from);
    Some(kept.unwrap_or(path))
}

#[cfg(target_os = "linux")]
fn is_zombie(pid: u32) -> bool {
    process_stat(pid).is_some_and(|(state, _)| matches!(state.as_str(), "Z" | "X"))
}

#[cfg(target_os = "linux")]
fn process_stat(pid: u32) -> Option<(String, String)> {
    parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

#[cfg(not(target_os = "linux"))]
fn is_zombie(_pid: u32) -> bool {
    false
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{c_int, c_void};

    // Part of libSystem, which every program links.
    unsafe extern "C" {
        fn proc_pidinfo(
            pid: c_int,
            flavor: c_int,
            arg: u64,
            buffer: *mut c_void,
            size: c_int,
        ) -> c_int;
        fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    }

    const PROC_PIDTBSDINFO: c_int = 3;
    /// `struct proc_bsdinfo`; the seconds and microseconds of the start are its last two fields.
    const INFO_BYTES: usize = 136;
    const PATH_BYTES: usize = 4096;

    pub fn start_time(pid: u32) -> Option<String> {
        let mut info = [0u8; INFO_BYTES];
        // SAFETY: the buffer has the size that is passed and outlives the call.
        let read = unsafe {
            let size = c_int::try_from(INFO_BYTES).ok()?;
            proc_pidinfo(
                pid.try_into().ok()?,
                PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if usize::try_from(read) != Ok(INFO_BYTES) {
            return None;
        }
        let field = |at: usize| Some(u64::from_ne_bytes(info.get(at..at + 8)?.try_into().ok()?));
        Some((field(120)? * 1_000_000 + field(128)?).to_string())
    }

    pub fn program(pid: u32) -> Option<std::path::PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let mut path = vec![0u8; PATH_BYTES];
        // SAFETY: the buffer has the size that is passed and outlives the call.
        let length = unsafe {
            let size = u32::try_from(PATH_BYTES).ok()?;
            proc_pidpath(pid.try_into().ok()?, path.as_mut_ptr().cast(), size)
        };
        let length = usize::try_from(length).ok().filter(|&length| length > 0)?;
        path.truncate(length);
        Some(std::ffi::OsString::from_vec(path).into())
    }
}
#[cfg(target_os = "macos")]
pub use macos::{program, start_time};

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetProcessTimes(
            process: *mut c_void,
            created: *mut u64,
            exited: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
        fn QueryFullProcessImageNameW(
            process: *mut c_void,
            flags: u32,
            name: *mut u16,
            length: *mut u32,
        ) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const PATH_UNITS: usize = 32_768;

    fn with_process<T>(pid: u32, ask: impl FnOnce(*mut c_void) -> Option<T>) -> Option<T> {
        // SAFETY: the handle is checked, given to `ask` while it is open and closed once.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let answer = ask(process);
            CloseHandle(process);
            answer
        }
    }

    pub fn start_time(pid: u32) -> Option<String> {
        with_process(pid, |process| {
            // A FILETIME is two 32-bit halves, the low one first, as in a little-endian u64.
            let [mut created, mut exited, mut kernel, mut user] = [0u64; 4];
            // SAFETY: the handle is open and all four places outlive the call.
            let known = unsafe {
                GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) != 0
            };
            known.then(|| created.to_string())
        })
    }

    pub fn program(pid: u32) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        with_process(pid, |process| {
            let mut name = vec![0u16; PATH_UNITS];
            let mut length = u32::try_from(PATH_UNITS).ok()?;
            // SAFETY: the handle is open and `length` is the size of the buffer.
            let known = unsafe {
                QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut length) != 0
            };
            let name = name.get(..usize::try_from(length).ok()?)?;
            known.then(|| std::ffi::OsString::from_wide(name).into())
        })
    }
}
#[cfg(windows)]
pub use windows::{program, start_time};

/// State and start time, fields 3 and 22. The name before them can hold spaces and parentheses.
#[cfg(any(target_os = "linux", test))]
fn parse_stat(raw: &str) -> Option<(String, String)> {
    let mut fields = raw[raw.rfind(')')? + 1..].split_ascii_whitespace();
    let state = fields.next()?;
    let start = fields.nth(18)?;
    Some((state.to_owned(), start.to_owned()))
}

#[cfg(unix)]
fn exists(pid: u32) -> Liveness {
    let Some(pid) = unix_pid(pid) else {
        return Liveness::Dead;
    };
    match rustix::process::test_kill_process(pid) {
        Ok(()) => Liveness::Alive,
        Err(rustix::io::Errno::PERM) => Liveness::Foreign,
        Err(_) => Liveness::Dead,
    }
}

#[cfg(unix)]
fn unix_pid(pid: u32) -> Option<rustix::process::Pid> {
    rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)
}

#[cfg(windows)]
fn exists(pid: u32) -> Liveness {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: i32 = 5;
    // SAFETY: the handle is checked, used only here and closed once; `code` outlives the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            let denied =
                std::io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
            return if denied {
                Liveness::Foreign
            } else {
                Liveness::Dead
            };
        }
        let mut code = 0;
        let known = GetExitCodeProcess(process, &mut code) != 0;
        CloseHandle(process);
        if known && code != STILL_ACTIVE {
            Liveness::Dead
        } else {
            Liveness::Alive
        }
    }
}

/// The name of a signal by its number on this system, such as `SIGKILL`.
#[cfg(unix)]
pub fn signal_name(number: i32) -> String {
    use rustix::process::Signal;
    let known = [
        (Signal::HUP, "SIGHUP"),
        (Signal::INT, "SIGINT"),
        (Signal::QUIT, "SIGQUIT"),
        (Signal::ILL, "SIGILL"),
        (Signal::TRAP, "SIGTRAP"),
        (Signal::ABORT, "SIGABRT"),
        (Signal::BUS, "SIGBUS"),
        (Signal::FPE, "SIGFPE"),
        (Signal::KILL, "SIGKILL"),
        (Signal::USR1, "SIGUSR1"),
        (Signal::SEGV, "SIGSEGV"),
        (Signal::USR2, "SIGUSR2"),
        (Signal::PIPE, "SIGPIPE"),
        (Signal::ALARM, "SIGALRM"),
        (Signal::TERM, "SIGTERM"),
        (Signal::XCPU, "SIGXCPU"),
        (Signal::XFSZ, "SIGXFSZ"),
        (Signal::SYS, "SIGSYS"),
    ];
    known
        .iter()
        .find(|(signal, _)| signal.as_raw() == number)
        .map_or_else(
            || format!("signal {number}"),
            |(_, name)| (*name).to_owned(),
        )
}

/// Asks the process to end, forces it after two seconds, and resolves once it has ended: until then
/// Windows keeps the folder it works in busy.
pub fn end_process(child: &mut Child) -> BoxFuture<'_, ()> {
    Box::pin(async move {
        ask_to_end(child);
        if tokio::time::timeout(Duration::from_secs(2), child.wait())
            .await
            .is_err()
        {
            let _ = child.kill().await;
        }
    })
}

#[cfg(unix)]
fn ask_to_end(child: &mut Child) {
    if let Some(pid) = child.id().and_then(unix_pid) {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    }
}

#[cfg(windows)]
fn ask_to_end(child: &mut Child) {
    let _ = child.start_kill();
}

/// Writes all of `data` and closes the pipe. A child that ends before it has read everything is no
/// failure here: its exit status tells the caller.
pub fn feed(mut pipe: ChildStdin, data: Vec<u8>) -> BoxFuture<'static, ()> {
    Box::pin(async move {
        if pipe.write_all(&data).await.is_ok() {
            let _ = pipe.shutdown().await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::parse_stat;

    #[test]
    fn reads_state_and_start_after_a_name_with_parentheses() {
        let rest = (4..=30)
            .map(|field| field.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let stat = parse_stat(&format!("12 (a) b (c) S {rest}"));
        assert_eq!(stat, Some(("S".to_owned(), "22".to_owned())));
        assert_eq!(parse_stat("12 (a) S 1"), None);
        assert_eq!(parse_stat("nonsense"), None);
    }
}

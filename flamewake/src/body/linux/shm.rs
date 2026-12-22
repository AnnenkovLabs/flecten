//! A shared memory file the compositor can read or write, and a poll that waits on a Wayland connection.

use std::os::fd::{FromRawFd, OwnedFd, RawFd};

pub struct Shm {
    pub fd: OwnedFd,
    ptr: *mut u8,
    pub len: usize,
}

// The mapping is private to the thread that owns the value.
unsafe impl Send for Shm {}

impl Shm {
    pub fn new(len: usize) -> std::io::Result<Self> {
        unsafe {
            let raw = libc::memfd_create(c"flamewake".as_ptr(), libc::MFD_CLOEXEC);
            if raw < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let fd = OwnedFd::from_raw_fd(raw);
            if libc::ftruncate(raw, len as i64) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let ptr = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, raw, 0);
            if ptr == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Shm { fd, ptr: ptr.cast(), len })
        }
    }
    pub fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.ptr.cast(), self.len) };
    }
}

/// True when the descriptor has something to read within `ms` milliseconds.
pub fn readable(fd: RawFd, ms: i32) -> bool {
    let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    unsafe { libc::poll(&mut p, 1, ms) > 0 }
}

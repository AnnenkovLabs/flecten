//! Sizes of what lies on disk.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use fl_base::json::to_fixed;
use fl_base::{Abort, Error, Result};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Size {
    pub(super) bytes: u64,
    pub(super) files: u64,
    /// The time limit ended the walk, so the real size is larger.
    pub(super) partial: bool,
}

impl Size {
    pub(super) fn add(&mut self, more: Size) {
        self.bytes += more.bytes;
        self.files += more.files;
        self.partial |= more.partial;
    }
}

fn listed(path: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(path) {
        Ok(entries) => entries
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<_>>()
            .map_err(|error| Error::file("list", path, error)),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(Vec::new())
        }
        Err(error) => Err(Error::file("list", path, error)),
    }
}

/// Visits every file under `roots` until the deadline; says whether it ran out of time. Links are
/// never followed and entries that vanish meanwhile are skipped.
pub(super) fn walk(
    roots: Vec<PathBuf>,
    signal: &Abort,
    deadline: Instant,
    mut file: impl FnMut(PathBuf, &fs::Metadata),
) -> Result<bool> {
    let mut pending = roots;
    while let Some(next) = pending.pop() {
        signal.check()?;
        if Instant::now() > deadline {
            return Ok(true);
        }
        let Ok(info) = fs::symlink_metadata(&next) else {
            continue;
        };
        if info.is_dir() {
            pending.extend(listed(&next)?);
        } else if info.is_file() {
            file(next, &info);
        }
    }
    Ok(false)
}

/// Bytes under `path`.
pub(super) fn measure(path: &Path, signal: &Abort, deadline: Instant) -> Result<Size> {
    let mut total = Size::default();
    total.partial = walk(vec![path.to_owned()], signal, deadline, |_, info| {
        total.bytes += info.len();
        total.files += 1;
    })?;
    Ok(total)
}

/// Paths directly inside a real folder; a link in its place counts as empty.
pub(super) fn entries(path: &Path) -> Result<Vec<PathBuf>> {
    match fs::symlink_metadata(path) {
        Ok(info) if info.is_dir() => listed(path),
        _ => Ok(Vec::new()),
    }
}

#[cfg(unix)]
pub(super) fn free_bytes(path: &Path) -> Result<u64> {
    let info =
        rustix::fs::statvfs(path).map_err(|error| Error::file("measure", path, error.into()))?;
    Ok(info.f_bavail.saturating_mul(info.f_frsize))
}

#[cfg(windows)]
pub(super) fn free_bytes(path: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // The path is zero-terminated and the unused outputs may be null.
    #[allow(unsafe_code, reason = "no safe wrapper in the dependencies")]
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(Error::file(
            "measure",
            path,
            std::io::Error::last_os_error(),
        ));
    }
    Ok(available)
}

pub(super) fn bytes(value: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut size = value as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{value} bytes");
    }
    format!("{} {}", to_fixed(size, 1), UNITS[unit])
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_read_in_binary_units() {
        assert_eq!(super::bytes(0), "0 bytes");
        assert_eq!(super::bytes(1023), "1023 bytes");
        assert_eq!(super::bytes(1536), "1.5 KB");
        assert_eq!(super::bytes(1 << 50), "1024.0 TB");
    }
}

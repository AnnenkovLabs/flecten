use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use crate::{Error, Result, codes, strings};

/// The whole file, or `TOO_LARGE` when it exceeds `max` bytes.
pub fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(|error| Error::file("read", path, error))?;
    let (bytes, more) = read_up_to(file, max).map_err(|error| Error::file("read", path, error))?;
    if more {
        let text = format!("Cannot read {}: it exceeds {max} bytes", path.display());
        return Err(Error::new(codes::TOO_LARGE, text));
    }
    Ok(bytes)
}

/// `read_bounded`, or nothing when there is no such file.
pub fn read_optional(path: &Path, max: u64) -> Result<Option<Vec<u8>>> {
    match read_bounded(path, max) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.code == codes::NOT_FOUND => Ok(None),
        Err(error) => Err(error),
    }
}

/// `read_bounded` as text; bytes that are not UTF-8 become U+FFFD.
pub fn read_text(path: &Path, max: u64) -> Result<String> {
    read_bounded(path, max).map(strings::lossy)
}

/// At most the first `max` bytes, and whether the file has more.
pub fn read_start(path: &Path, max: u64) -> Result<(Vec<u8>, bool)> {
    File::open(path)
        .and_then(|file| read_up_to(file, max))
        .map_err(|error| Error::file("read", path, error))
}

fn read_up_to(file: File, max: u64) -> io::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut bytes)?;
    let more = bytes.len() as u64 > max;
    if more {
        bytes.truncate(max as usize);
    }
    Ok((bytes, more))
}

/// Opens a regular file and nothing else: no symbolic link in its place, no pipe or device that
/// would block. Fails with `NOT_A_FILE` otherwise.
pub fn open_regular(path: &Path) -> Result<File> {
    let refused = || {
        Error::new(
            codes::NOT_A_FILE,
            format!("Not a regular file: {}", path.display()),
        )
    };
    let file = match open_no_follow(path) {
        Ok(file) => file,
        Err(_) if path.symlink_metadata().is_ok_and(|info| !info.is_file()) => {
            return Err(refused());
        }
        Err(error) => return Err(Error::file("read", path, error)),
    };
    let info = file
        .metadata()
        .map_err(|error| Error::file("read", path, error))?;
    if info.is_file() {
        Ok(file)
    } else {
        Err(refused())
    }
}

#[cfg(unix)]
fn open_no_follow(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// With this flag the handle is the link itself, which is no regular file.
#[cfg(windows)]
fn open_no_follow(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

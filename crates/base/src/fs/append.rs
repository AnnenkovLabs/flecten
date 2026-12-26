use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::durable::{create_dir_durable, parent_of, sync_directory};
use crate::{Error, Result};

/// A log file that only grows. One process may write it at a time.
pub struct AppendFile {
    file: File,
    path: PathBuf,
    len: u64,
}

impl AppendFile {
    /// Opens the file, or creates it with exactly `mode` and syncs its name.
    pub fn open(path: &Path, mode: Option<u32>) -> Result<Self> {
        let fail = |error| Error::file("open", path, error);
        create_dir_durable(parent_of(path), None)?;
        let is_new = !path.exists();
        let mut options = super::options_with_mode(mode);
        let file = options
            .read(true)
            .append(true)
            .create(true)
            .open(path)
            .map_err(fail)?;
        if is_new {
            super::set_mode(&file, mode).map_err(fail)?;
            file.sync_all().map_err(fail)?;
            sync_directory(parent_of(path))?;
        }
        let len = file.metadata().map_err(fail)?.len();
        Ok(Self {
            file,
            path: path.to_owned(),
            len,
        })
    }

    /// Ends a last line that a crash left without its line break.
    pub fn end_line(&mut self) -> Result<()> {
        if self.len == 0 {
            return Ok(());
        }
        let mut last = [0];
        self.file
            .seek(SeekFrom::Start(self.len - 1))
            .and_then(|_| self.file.read_exact(&mut last))
            .map_err(|error| self.failed(error))?;
        if last == *b"\n" {
            Ok(())
        } else {
            self.append(b"\n", true)
        }
    }

    /// Adds `bytes` whole or not at all, and with `sync` waits until the disk has them.
    pub fn append(&mut self, bytes: &[u8], sync: bool) -> Result<()> {
        if let Err(error) = self.file.write_all(bytes) {
            // A full disk can take a part; without it the next line would grow out of a torn one.
            let _ = self.file.set_len(self.len);
            return Err(self.failed(error));
        }
        self.len += bytes.len() as u64;
        if sync { self.sync() } else { Ok(()) }
    }

    pub fn sync(&mut self) -> Result<()> {
        self.file.sync_data().map_err(|error| self.failed(error))
    }

    /// The size of the file in bytes.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn failed(&self, error: std::io::Error) -> Error {
        Error::file("write", &self.path, error)
    }
}

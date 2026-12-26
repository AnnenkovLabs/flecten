//! A minimal ZIP reader: stored and deflate entries, no encryption, no ZIP64.

use std::collections::HashSet;
use std::io::Read;

use fl_base::{Error, Result};

const MAX_UNPACKED: u64 = 500 * 1024 * 1024;
const MAX_ENTRIES: u16 = 20_000;

pub(crate) struct ZipEntry {
    pub name: String,
    pub directory: bool,
    #[cfg_attr(not(unix), allow(dead_code))]
    pub executable: bool,
    deflated: bool,
    packed: usize,
    local: usize,
}

/// The archive and its size budget, which all entries share.
pub(crate) struct Zip<'a> {
    data: &'a [u8],
    budget: u64,
}

pub(crate) fn bad(reason: impl std::fmt::Display) -> Error {
    Error::invalid(format!("Invalid extension file: {reason}"))
}

fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    let slice = at.checked_add(N).and_then(|end| data.get(at..end));
    slice
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| bad("truncated archive"))
}

fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    bytes(data, at).map(u16::from_le_bytes)
}

fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    bytes(data, at).map(u32::from_le_bytes)
}

fn safe_name(name: &str) -> bool {
    if name.contains(['\\', '\0']) || name.chars().nth(1) == Some(':') {
        return false;
    }
    let path = name.strip_suffix('/').unwrap_or(name);
    path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// The entries of the central directory.
pub(crate) fn read_zip(data: &[u8]) -> Result<(Zip<'_>, Vec<ZipEntry>)> {
    let last = data
        .len()
        .checked_sub(22)
        .ok_or_else(|| bad("not a ZIP archive"))?;
    let end = (last.saturating_sub(0xffff)..=last)
        .rev()
        .find(|&at| u32_at(data, at).is_ok_and(|mark| mark == 0x0605_4b50))
        .ok_or_else(|| bad("not a ZIP archive"))?;
    let count = u16_at(data, end + 10)?;
    let offset = u32_at(data, end + 16)?;
    if count == 0xffff || offset == 0xffff_ffff {
        return Err(bad("ZIP64 is not supported"));
    }
    if count > MAX_ENTRIES {
        return Err(bad("too many files"));
    }
    let mut at = offset as usize;
    let mut names = HashSet::new();
    let mut entries = Vec::new();
    for _ in 0..count {
        if u32_at(data, at)? != 0x0201_4b50 {
            return Err(bad("broken directory"));
        }
        let flags = u16_at(data, at + 8)?;
        let method = u16_at(data, at + 10)?;
        let packed = u32_at(data, at + 20)? as usize;
        let length = usize::from(u16_at(data, at + 28)?);
        let extra = usize::from(u16_at(data, at + 30)?) + usize::from(u16_at(data, at + 32)?);
        let mode = u32_at(data, at + 38)? >> 16;
        let local = u32_at(data, at + 42)? as usize;
        let raw = data
            .get(at + 46..at + 46 + length)
            .ok_or_else(|| bad("broken directory"))?;
        let name = String::from_utf8_lossy(raw).into_owned();
        at += 46 + length + extra;
        if flags & 1 != 0 {
            return Err(bad("encrypted files are not supported"));
        }
        if method != 0 && method != 8 {
            return Err(bad("unsupported compression"));
        }
        if !safe_name(&name) {
            return Err(bad(format!("unsafe path {name}")));
        }
        if mode & 0o170_000 == 0o120_000 {
            return Err(bad("symbolic links are not allowed"));
        }
        if !names.insert(name.clone()) {
            return Err(bad(format!("duplicate path {name}")));
        }
        entries.push(ZipEntry {
            directory: name.ends_with('/'),
            executable: mode & 0o111 != 0,
            deflated: method == 8,
            name,
            packed,
            local,
        });
    }
    Ok((
        Zip {
            data,
            budget: MAX_UNPACKED,
        },
        entries,
    ))
}

impl Zip<'_> {
    /// Unpacks an entry. The limit holds while inflating: the sizes written in the archive are not
    /// trusted.
    pub fn read(&mut self, entry: &ZipEntry) -> Result<Vec<u8>> {
        if u32_at(self.data, entry.local)? != 0x0403_4b50 {
            return Err(bad("broken entry"));
        }
        let skip = usize::from(u16_at(self.data, entry.local + 26)?)
            + usize::from(u16_at(self.data, entry.local + 28)?);
        let start = entry.local + 30 + skip;
        let body = self
            .data
            .get(start..start + entry.packed)
            .ok_or_else(|| bad("broken entry"))?;
        let bytes = if entry.deflated {
            let mut out = Vec::new();
            let decoder = flate2::read::DeflateDecoder::new(body);
            decoder
                .take(self.budget + 1)
                .read_to_end(&mut out)
                .map_err(|_| bad("broken entry"))?;
            out
        } else {
            body.to_vec()
        };
        self.budget = self
            .budget
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| bad("too large when unpacked"))?;
        Ok(bytes)
    }
}

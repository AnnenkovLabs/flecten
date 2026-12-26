//! The zip format: the end record and the central directory. Every read is bounds checked.

use std::io::Read;

use fl_base::{Error, Result};

const END: u32 = 0x0605_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;
/// The end record is at most this far from the end of the file.
pub(crate) const END_SEARCH: u64 = 22 + 65_535;
const SYMLINK: u32 = 0o120_000;
const TYPE_MASK: u32 = 0o170_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    pub method: u16,
    pub crc: u32,
    pub packed: u64,
    pub size: u64,
    /// The Unix mode; 0 when the archive was made elsewhere.
    pub mode: u32,
    pub offset: u64,
    /// Where the next entry (or the central directory) starts.
    pub end: u64,
}

impl ZipEntry {
    pub(crate) fn is_link(&self) -> bool {
        self.mode & TYPE_MASK == SYMLINK
    }
}

pub(crate) struct End {
    pub count: usize,
    pub length: u64,
    pub start: u64,
}

pub(crate) fn bytes(data: &[u8], at: usize, length: usize) -> Option<&[u8]> {
    data.get(at..at.checked_add(length)?)
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes(data, at, 2)?.try_into().ok()?))
}

pub(crate) fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes(data, at, 4)?.try_into().ok()?))
}

/// The end record in the last bytes of an archive.
pub(crate) fn find_end(tail: &[u8]) -> Option<End> {
    let last = tail.len().checked_sub(22)?;
    let at = (last.saturating_sub(65_535)..=last)
        .rev()
        .find(|&at| u32_at(tail, at) == Some(END))?;
    Some(End {
        count: u16_at(tail, at + 10)?.into(),
        length: u32_at(tail, at + 12)?.into(),
        start: u32_at(tail, at + 16)?.into(),
    })
}

/// `count` records of the central directory, in the order they are written.
pub(crate) fn entries(central: &[u8], count: usize) -> Option<Vec<ZipEntry>> {
    let mut found = Vec::with_capacity(count.min(central.len() / 46));
    let mut at = 0;
    for _ in 0..count {
        if u32_at(central, at)? != CENTRAL {
            return None;
        }
        let unix = *central.get(at + 5)? == 3;
        let name = usize::from(u16_at(central, at + 28)?);
        let extra = usize::from(u16_at(central, at + 30)?);
        let comment = usize::from(u16_at(central, at + 32)?);
        found.push(ZipEntry {
            name: String::from_utf8_lossy(bytes(central, at + 46, name)?).into_owned(),
            method: u16_at(central, at + 10)?,
            crc: u32_at(central, at + 16)?,
            packed: u32_at(central, at + 20)?.into(),
            size: u32_at(central, at + 24)?.into(),
            mode: if unix {
                u32_at(central, at + 38)? >> 16
            } else {
                0
            },
            offset: u32_at(central, at + 42)?.into(),
            end: 0,
        });
        at += 46 + name + extra + comment;
    }
    Some(found)
}

/// The content of `entry`, whose local header is at `at` in `data`; size and checksum must match.
pub(crate) fn content(entry: &ZipEntry, data: &[u8], at: usize) -> Result<Vec<u8>> {
    let name = &entry.name;
    let damaged = || Error::invalid(format!("Damaged file in the archive: {name}"));
    if u32_at(data, at) != Some(LOCAL) {
        return Err(damaged());
    }
    let skip = usize::from(u16_at(data, at + 26).ok_or_else(damaged)?)
        + usize::from(u16_at(data, at + 28).ok_or_else(damaged)?);
    let packed = bytes(data, at + 30 + skip, entry.packed as usize).ok_or_else(damaged)?;
    let content = match entry.method {
        0 => packed.to_vec(),
        8 => {
            let mut out = Vec::new();
            // One byte over the named size shows a lie without unpacking the rest.
            flate2::read::DeflateDecoder::new(packed)
                .take(entry.size + 1)
                .read_to_end(&mut out)
                .map_err(|_| damaged())?;
            out
        }
        _ => return Err(Error::invalid(format!("Unsupported compression: {name}"))),
    };
    let mut crc = flate2::Crc::new();
    crc.update(&content);
    if content.len() as u64 != entry.size || crc.sum() != entry.crc {
        return Err(damaged());
    }
    Ok(content)
}

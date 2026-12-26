//! Telling text from binary and reading and writing the encodings of text files.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::{Error, Result};

/// Bytes looked at to tell text from binary and to find a BOM.
pub const SAMPLE_BYTES: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
}

/// What the start of a file says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Detected {
    pub encoding: Encoding,
    pub bom_bytes: usize,
    pub binary: bool,
}

/// The text of a file and how to write it back. A UTF-8 BOM stays as `U+FEFF` in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub encoding: Encoding,
    pub bom_bytes: usize,
}

fn looks_binary_utf8(sample: &[u8], bom_bytes: usize) -> bool {
    if sample.contains(&0) {
        return true;
    }
    let body = &sample[bom_bytes..];
    if body.is_empty() {
        return false;
    }
    if let Err(error) = std::str::from_utf8(body) {
        // A full sample may end inside a character; that is no error.
        let split_tail = sample.len() >= SAMPLE_BYTES && error.error_len().is_none();
        if !split_tail {
            return true;
        }
    }
    let control = body
        .iter()
        .filter(|&&byte| (byte < 0x20 && !matches!(byte, 0x09..=0x0d | 0x1b)) || byte == 0x7f)
        .count();
    control * 10 > body.len() * 3
}

/// A BOM decides UTF-16; otherwise UTF-8, unless NUL, invalid UTF-8 or many control bytes.
pub fn detect_encoding(sample: &[u8]) -> Detected {
    let utf16 = |encoding| Detected {
        encoding,
        bom_bytes: 2,
        binary: false,
    };
    if sample.starts_with(&[0xff, 0xfe]) {
        return utf16(Encoding::Utf16Le);
    }
    if sample.starts_with(&[0xfe, 0xff]) {
        return utf16(Encoding::Utf16Be);
    }
    let bom_bytes = if sample.starts_with(&[0xef, 0xbb, 0xbf]) {
        3
    } else {
        0
    };
    Detected {
        encoding: Encoding::Utf8,
        bom_bytes,
        binary: looks_binary_utf8(sample, bom_bytes),
    }
}

/// The first `limit` bytes of a file of `size` bytes.
pub fn sample_file(path: &Path, size: u64, limit: usize) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    File::open(path)
        .and_then(|file| file.take(size.min(limit as u64)).read_to_end(&mut buffer))
        .map_err(|error| Error::file("read", path, error))?;
    Ok(buffer)
}

fn decode_utf16(body: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let (pairs, rest) = body.as_chunks::<2>();
    let units = pairs.iter().map(|&pair| unit(pair));
    let mut text: String = char::decode_utf16(units)
        .map(|char| char.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if !rest.is_empty() {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

/// Decodes a whole file; bytes that fit no character become `U+FFFD`.
pub fn decode_file_bytes(bytes: &[u8]) -> Decoded {
    let Detected {
        encoding,
        bom_bytes,
        ..
    } = detect_encoding(&bytes[..bytes.len().min(SAMPLE_BYTES)]);
    let text = match encoding {
        // The UTF-8 BOM is part of the bytes decoded here, so it stays in the text.
        Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Encoding::Utf16Le => decode_utf16(&bytes[bom_bytes..], u16::from_le_bytes),
        Encoding::Utf16Be => decode_utf16(&bytes[bom_bytes..], u16::from_be_bytes),
    };
    Decoded {
        text,
        encoding,
        bom_bytes,
    }
}

type Unit = fn(u16) -> [u8; 2];

/// The bytes that keep a file in its encoding.
pub fn encode_file_text(text: &str, encoding: Encoding, bom_bytes: usize) -> Vec<u8> {
    let (bom, unit): ([u8; 2], Unit) = match encoding {
        Encoding::Utf8 => {
            let bom = bom_bytes == 3 && !text.starts_with('\u{feff}');
            let prefix: &[u8] = if bom { &[0xef, 0xbb, 0xbf] } else { &[] };
            return [prefix, text.as_bytes()].concat();
        }
        Encoding::Utf16Le => ([0xff, 0xfe], u16::to_le_bytes),
        Encoding::Utf16Be => ([0xfe, 0xff], u16::to_be_bytes),
    };
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let prefix = if bom_bytes == 2 { &bom[..] } else { &[] };
    prefix
        .iter()
        .copied()
        .chain(body.encode_utf16().flat_map(unit))
        .collect()
}

//! Text of a file that arrives piece by piece.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use fl_base::strings::Utf8Decoder;
use fl_base::{Abort, Error, Result};
use fl_tool_util::Encoding;

const CHUNK_BYTES: usize = 64 * 1024;

enum Decoder {
    Utf8(Utf8Decoder),
    Utf16 {
        unit: fn([u8; 2]) -> u16,
        /// Bytes of a unit or a surrogate pair that the last piece cut.
        rest: Vec<u8>,
    },
}

impl Decoder {
    fn push(&mut self, bytes: &[u8], last: bool) -> String {
        match self {
            Self::Utf8(decoder) => {
                let mut text = decoder.push(bytes);
                if last {
                    text.push_str(&decoder.finish());
                }
                text
            }
            Self::Utf16 { unit, rest } => {
                rest.extend_from_slice(bytes);
                let (pairs, _) = rest.as_chunks::<2>();
                let mut units: Vec<u16> = pairs.iter().map(|&pair| unit(pair)).collect();
                if !last && units.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
                    units.pop();
                }
                let used = units.len() * 2;
                let mut text: String = char::decode_utf16(units)
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                rest.drain(..used);
                if last && !rest.is_empty() {
                    text.push(char::REPLACEMENT_CHARACTER);
                }
                text
            }
        }
    }
}

/// Gives the text after `bom_bytes` to `take` until it says to stop. True when the end was reached.
pub(super) fn decode_chunks(
    path: &Path,
    encoding: Encoding,
    bom_bytes: usize,
    signal: &Abort,
    take: &mut dyn FnMut(&str) -> Result<bool>,
) -> Result<bool> {
    let failed = |error| Error::file("read", path, error);
    let mut file = File::open(path).map_err(failed)?;
    file.seek(SeekFrom::Start(bom_bytes as u64))
        .map_err(failed)?;
    let mut decoder = match encoding {
        Encoding::Utf8 => Decoder::Utf8(Utf8Decoder::default()),
        Encoding::Utf16Le => Decoder::Utf16 {
            unit: u16::from_le_bytes,
            rest: Vec::new(),
        },
        Encoding::Utf16Be => Decoder::Utf16 {
            unit: u16::from_be_bytes,
            rest: Vec::new(),
        },
    };
    let mut buffer = vec![0; CHUNK_BYTES];
    loop {
        signal.check()?;
        let size = file.read(&mut buffer).map_err(failed)?;
        let text = decoder.push(&buffer[..size], size == 0);
        if !take(&text)? {
            return Ok(false);
        }
        if size == 0 {
            return Ok(true);
        }
    }
}

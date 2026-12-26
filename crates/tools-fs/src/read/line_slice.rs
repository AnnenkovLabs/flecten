//! A part of one long line, with a cursor of its own.

use std::path::Path;

use fl_base::Result;
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::{Detected, decode_file_bytes};
use serde_json::json;

use super::decode::decode_chunks;
use super::run::MAX_FULL_READ_BYTES;
use crate::support::{failed, succeeded};

#[derive(Default)]
struct Cursor {
    line: usize,
    skipped: usize,
    text: String,
    complete: bool,
    more: bool,
    found: bool,
    split: bool,
}

// ponytail: the cursor scans the bytes before it again each time; a byte cursor bound to the file
// would serve lines of many gigabytes.
pub(super) fn read(
    path: &Path,
    context: &ToolContext,
    detected: Detected,
    offset: usize,
    from: usize,
    max_bytes: usize,
) -> Result<ToolResult> {
    let budget = max_bytes.saturating_sub(format!("{offset}: ").len() + 1);
    if budget < 4 {
        return Ok(failed("Read output budget is too small for a character."));
    }
    let mut at = Cursor {
        line: 1,
        ..Cursor::default()
    };
    decode_chunks(
        path,
        detected.encoding,
        detected.bom_bytes,
        &context.signal,
        &mut |decoded| {
            let mut rest = decoded;
            while !rest.is_empty() {
                let newline = rest.find('\n');
                if at.line == offset {
                    at.found = true;
                    for character in rest[..newline.unwrap_or(rest.len())].chars() {
                        if at.skipped < from {
                            if at.skipped + character.len_utf16() > from {
                                at.split = true;
                                return Ok(false);
                            }
                            at.skipped += character.len_utf16();
                            continue;
                        }
                        if at.text.len() + character.len_utf8() > budget {
                            at.more = true;
                            return Ok(false);
                        }
                        at.text.push(character);
                    }
                    if newline.is_some() {
                        at.complete = true;
                        return Ok(false);
                    }
                }
                let Some(newline) = newline else {
                    break;
                };
                at.line += 1;
                rest = &rest[newline + 1..];
            }
            Ok(true)
        },
    )?;
    if at.split {
        return Ok(failed("Read cursor splits a Unicode character."));
    }
    if !at.found || at.skipped < from {
        return Ok(failed("Read cursor is beyond the requested line."));
    }
    if std::fs::metadata(path).is_ok_and(|info| info.len() <= MAX_FULL_READ_BYTES)
        && let Ok(bytes) = std::fs::read(path)
    {
        context
            .reads
            .record(&path.to_string_lossy(), &decode_file_bytes(&bytes).text);
    }
    let next = at.skipped + fl_base::utf16::len(&at.text);
    let (cursor, footer) = if at.more {
        (
            json!({ "offset": offset, "characterOffset": next }),
            format!(
                "[Long lines clipped. Line continues. Use offset={offset}, characterOffset={next}.]"
            ),
        )
    } else {
        (
            json!({ "offset": offset + 1 }),
            format!(
                "[Line complete. Use offset={} for the next line.]",
                offset + 1
            ),
        )
    };
    Ok(succeeded(
        format!("{offset}: {}\n\n{footer}", at.text.replace('\r', "")),
        json!({
            "kind": "read", "path": path, "start": offset, "end": offset,
            "characterOffset": from, "nextCursor": cursor, "longLine": true,
        }),
    ))
}

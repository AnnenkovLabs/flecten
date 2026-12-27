//! Sends the Lines state of this computer to the server.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{BoxFuture, Error, Result, task};
use serde_json::{Value, json};

use super::lines_import::stamp;
use super::tree_digest::{Digest, migration_files, tree_digest};

/// Carries one command to the server over the link.
pub type MigrateSend = Arc<dyn Fn(Value) -> BoxFuture<'static, Result<Value>> + Send + Sync>;

/// One command carries at most this many UTF-16 units of file text; escaping can make each six
/// bytes, far below the frame limit.
const CHUNK_UNITS: usize = 500_000;
/// The server accepts this many files in one command.
const CHUNK_FILES: usize = 2000;

/// Splits a text into pieces of at most `limit` UTF-16 units, never inside a character.
pub(crate) fn pieces(text: &str, limit: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut start, mut units) = (0, 0);
    for (at, char) in text.char_indices() {
        if units + char.len_utf16() > limit {
            pieces.push(&text[start..at]);
            (start, units) = (at, 0);
        }
        units += char.len_utf16();
    }
    pieces.push(&text[start..]);
    pieces
}

/// Every file of the move, long ones in pieces, grouped into commands.
fn chunks(profile: &Path) -> Result<Vec<Vec<Value>>> {
    let mut chunks = vec![Vec::new()];
    let mut size = 0;
    for (path, file) in migration_files(profile)? {
        // Pictures and other bytes that are no text travel as base64. A piece is `CHUNK_UNITS` long,
        // which divides by four, so each decodes alone.
        let (text, encoded) = match String::from_utf8(fs::read(file)?) {
            Ok(text) => (text, false),
            Err(error) => (STANDARD.encode(error.as_bytes()), true),
        };
        for (index, content) in pieces(&text, CHUNK_UNITS).into_iter().enumerate() {
            let length = fl_base::utf16::len(content);
            let held = chunks.last().map_or(0, Vec::len);
            if held > 0 && (size + length > CHUNK_UNITS || held >= CHUNK_FILES) {
                chunks.push(Vec::new());
                size = 0;
            }
            let mut part = json!({ "path": path, "content": content });
            if index > 0 {
                part["append"] = true.into();
            }
            if encoded {
                part["base64"] = true.into();
            }
            if let Some(chunk) = chunks.last_mut() {
                chunk.push(part);
            }
            size += length;
        }
    }
    Ok(chunks)
}

/// Sends everything under `<profile>/lines` and the personal Atlas `lines` folder. Only after the
/// server has confirmed that the number of files and their hash match does the local folder get
/// renamed to `lines.moved-<date and time>`; it is the backup and is never deleted. Any failure
/// before that leaves the local folder as it was.
pub fn migrate_lines(
    profile: std::path::PathBuf,
    send: MigrateSend,
) -> BoxFuture<'static, Result<()>> {
    Box::pin(async move {
        if !profile.join("lines").exists() {
            return Err(Error::invalid(
                "There is no Lines on this computer to move.",
            ));
        }
        let folder = profile.clone();
        let (expected, chunks): (Digest, Vec<Vec<Value>>) = task::blocking(
            "lines move",
            Box::new(move || Ok((tree_digest(&folder)?, chunks(&folder)?))),
        )
        .await?;
        let last = chunks.len() - 1;
        let mut confirmed = Value::Null;
        for (index, files) in chunks.into_iter().enumerate() {
            let mut command = json!({ "type": "server.import", "files": files });
            if index == 0 {
                command["begin"] = true.into();
            }
            if index == last {
                command["done"] = json!(expected);
            }
            confirmed = send(command).await?;
        }
        if fl_base::json::from_value::<Digest>(confirmed).ok() != Some(expected) {
            let message = "The server did not confirm that all lines arrived. Nothing was moved.";
            return Err(Error::invalid(message));
        }
        // Linking paused the local lines and that pause came along; the person did not ask for it.
        let _ = send(json!({ "type": "lines.resume" })).await;
        let moved = profile.join(format!("lines.moved-{}", stamp()));
        fs::rename(profile.join("lines"), moved)?;
        Ok(())
    })
}

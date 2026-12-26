use std::io::Read;

use fl_base::fs::open_regular;
use fl_base::strings::{self, trim};
use fl_base::{Abort, Error, Result, codes, utf16};
use serde_json::Value;

use crate::episodes::{recorded_steps, work_summary};
use crate::files::{file_name, has_extension};
use crate::formats::{assistant_words, is_auxiliary, json_documents, user_words};
use crate::sources::{FILE_LIMIT, SourceDiscovery, SourceFile, SourceMessage, safe};

/// Decompressed sessions larger than this are refused.
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

fn unpack(mut packed: &[u8]) -> Result<Vec<u8>> {
    use ruzstd::decoding::StreamingDecoder;
    use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};
    let broken = |error: &dyn std::fmt::Display| {
        Error::invalid(format!("Source file is not valid zstd: {error}"))
    };
    let mut output = Vec::new();
    while !packed.is_empty() {
        match StreamingDecoder::new(&mut packed) {
            Ok(decoder) => {
                decoder
                    .take(MAX_UNPACKED + 1 - output.len() as u64)
                    .read_to_end(&mut output)
                    .map_err(|error| broken(&error))?;
                if output.len() as u64 > MAX_UNPACKED {
                    return Err(Error::new(codes::TOO_LARGE, "Source file is oversized"));
                }
            }
            Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame {
                length,
                ..
            })) => packed = packed.get(length as usize..).unwrap_or_default(),
            Err(error) => return Err(broken(&error)),
        }
    }
    Ok(output)
}

fn contents(file: &SourceFile) -> Result<String> {
    let handle = open_regular(&file.path)?;
    let size = handle
        .metadata()
        .map_err(|error| Error::file("read", &file.path, error))?
        .len();
    if size > FILE_LIMIT {
        return Err(Error::new(
            codes::TOO_LARGE,
            "Source file is oversized or not regular",
        ));
    }
    let mut bytes = Vec::new();
    handle
        .take(FILE_LIMIT)
        .read_to_end(&mut bytes)
        .map_err(|error| Error::file("read", &file.path, error))?;
    if has_extension(&file.path, &["zst", "zstd"]) {
        bytes = unpack(&bytes)?;
    }
    Ok(strings::lossy(bytes))
}

/// The work of the agent since the person last spoke.
#[derive(Default)]
struct Stretch {
    steps: Vec<String>,
    reply: String,
    spoke: bool,
    /// Where the messages that still wait for their outcome start.
    waiting: usize,
}

impl Stretch {
    fn work(&self, secrets: &[String]) -> Option<String> {
        (!self.steps.is_empty()).then(|| safe(&work_summary(&self.steps), secrets))
    }

    /// Whatever the agent did since the last words belongs to them as their outcome.
    fn settle(&mut self, work: Option<String>, result: &mut [SourceMessage]) {
        let mut outcome: Vec<String> = work.into_iter().collect();
        if self.spoke {
            outcome.push(format!("Reply: {}", utf16::head(&self.reply, 1200)));
        }
        let outcome = outcome.join("\n");
        if !outcome.is_empty() {
            let outcome = utf16::head(&outcome, 4000);
            for message in &mut result[self.waiting..] {
                message.after = Some(outcome.to_owned());
            }
        }
        self.waiting = result.len();
        self.steps.clear();
        self.spoke = false;
    }
}

/// The messages of the person in one session file, each with the work around it.
pub fn read_session(
    source: &SourceDiscovery,
    file: &SourceFile,
    secrets: &[String],
    abort: &Abort,
) -> Result<Vec<SourceMessage>> {
    abort.check()?;
    let raw = contents(file)?;
    let id = source.source.id;
    let lines = has_extension(&file.path, &["jsonl"]) || file_name(&file.path).contains(".jsonl.");
    let documents: Vec<&str> = if lines {
        raw.split('\n').collect()
    } else {
        vec![&raw]
    };
    let mut result: Vec<SourceMessage> = Vec::new();
    let mut stretch = Stretch::default();
    for (index, document) in documents.into_iter().enumerate() {
        abort.check()?;
        if trim(document).is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(document) else {
            continue;
        };
        for record in json_documents(&value) {
            if is_auxiliary(id, record) {
                return Ok(Vec::new());
            }
            let assistant = assistant_words(id, record).join("\n");
            if !assistant.is_empty() {
                stretch.reply = safe(utf16::tail(&assistant, 4000), secrets);
                stretch.spoke = true;
            }
            stretch.steps.extend(recorded_steps(id, record));
            let mut words = user_words(id, record);
            words.retain(|text| !trim(text).is_empty());
            if words.is_empty() {
                continue;
            }
            let before = stretch.work(secrets);
            stretch.settle(before.clone(), &mut result);
            for text in words {
                if utf16::len(&text) > 16_000 || safe(&text, secrets) != text {
                    continue;
                }
                // The same short words about different work are different cases.
                let identity = match &before {
                    Some(before) => format!("{text}\n{before}"),
                    None => text.clone(),
                };
                let mut message = SourceMessage::new(
                    id,
                    file.session_id.clone(),
                    format!("{}:{}", file.path.display(), index + 1),
                    text,
                    &identity,
                );
                message.preceding_assistant =
                    Some(stretch.reply.clone()).filter(|reply| !reply.is_empty());
                message.before = before.clone();
                result.push(message);
            }
        }
    }
    let work = stretch.work(secrets);
    stretch.settle(work, &mut result);
    Ok(result)
}

//! The channel a Bun starter opens with `advanced` serialization: frames of a type byte, a length
//! and a value in the structured clone format of its engine. Only JSON values cross it.

use std::collections::VecDeque;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;

use fl_base::{Error, Result};
use serde_json::{Map, Number, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const VERSION_FRAME: u8 = 1;
const MESSAGE_FRAME: u8 = 2;
const CHANNEL_VERSION: u32 = 2;
const CLONE_VERSION: u32 = 14;
const END: u32 = u32::MAX;
const POOLED: u32 = u32::MAX - 1;
const LATIN1: u32 = 0x8000_0000;
const MAX_FRAME: u32 = 16 * 1024 * 1024;
const MAX_DEPTH: u8 = 16;

const ARRAY: u8 = 1;
const OBJECT: u8 = 2;
const UNDEFINED: u8 = 3;
const NULL: u8 = 4;
const INT: u8 = 5;
const ZERO: u8 = 6;
const ONE: u8 = 7;
const FALSE: u8 = 8;
const TRUE: u8 = 9;
const DOUBLE: u8 = 10;
const STRING: u8 = 16;
const EMPTY_STRING: u8 = 17;

pub(super) struct Channel {
    stream: tokio::net::UnixStream,
}

impl Channel {
    /// The channel named by `NODE_CHANNEL_FD`, when a starter opened one.
    pub fn inherited() -> Result<Option<Self>> {
        let Some(fd) = std::env::var("NODE_CHANNEL_FD")
            .ok()
            .and_then(|fd| fd.parse::<i32>().ok())
            .filter(|fd| *fd > 2)
        else {
            return Ok(None);
        };
        // SAFETY: the starter passed this descriptor for us alone, and it is taken once.
        let stream = UnixStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
        // Runtimes and shells started later must not hold the channel open.
        rustix::io::fcntl_setfd(&stream, rustix::io::FdFlags::CLOEXEC)
            .map_err(|error| Error::from(std::io::Error::from(error)))?;
        stream.set_nonblocking(true)?;
        Ok(Some(Self {
            stream: tokio::net::UnixStream::from_std(stream)?,
        }))
    }

    /// Opens a channel for `command`. The second value is its end, to drop once it has started.
    pub fn offer(command: &mut tokio::process::Command) -> Result<Option<(Self, OwnedFd)>> {
        let (ours, theirs) = UnixStream::pair()?;
        let theirs = OwnedFd::from(theirs);
        rustix::io::fcntl_setfd(&theirs, rustix::io::FdFlags::empty())
            .map_err(|error| Error::from(std::io::Error::from(error)))?;
        command
            .env("NODE_CHANNEL_FD", theirs.as_raw_fd().to_string())
            .env("NODE_CHANNEL_SERIALIZATION_MODE", "advanced");
        ours.set_nonblocking(true)?;
        let stream = tokio::net::UnixStream::from_std(ours)?;
        Ok(Some((Self { stream }, theirs)))
    }

    /// The next message; nothing when the channel ends or speaks something else.
    pub async fn receive(&mut self) -> Option<Value> {
        loop {
            let kind = self.stream.read_u8().await.ok()?;
            let word = self.stream.read_u32_le().await.ok()?;
            match kind {
                VERSION_FRAME => {}
                MESSAGE_FRAME if word <= MAX_FRAME => {
                    let mut data = vec![0; word as usize];
                    self.stream.read_exact(&mut data).await.ok()?;
                    return decode(&data);
                }
                _ => return None,
            }
        }
    }

    pub async fn send(&mut self, value: &Value) -> Result<()> {
        let data = encode(value);
        let mut frame = vec![VERSION_FRAME];
        frame.extend(CHANNEL_VERSION.to_le_bytes());
        frame.push(MESSAGE_FRAME);
        frame.extend((data.len() as u32).to_le_bytes());
        frame.extend(data);
        self.stream.write_all(&frame).await?;
        self.stream.flush().await?;
        Ok(())
    }
}

pub(super) fn encode(value: &Value) -> Vec<u8> {
    let mut out = CLONE_VERSION.to_le_bytes().to_vec();
    write_value(&mut out, value);
    out
}

fn word(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_le_bytes());
}

fn write_text(out: &mut Vec<u8>, text: &str) {
    if text.chars().all(|c| u32::from(c) < 256) {
        let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
        word(out, bytes.len() as u32 | LATIN1);
        out.extend(bytes);
    } else {
        let units: Vec<u16> = text.encode_utf16().collect();
        word(out, units.len() as u32);
        units.iter().for_each(|unit| out.extend(unit.to_le_bytes()));
    }
}

fn write_value(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Null => out.push(NULL),
        Value::Bool(flag) => out.push(if *flag { TRUE } else { FALSE }),
        Value::Number(number) => match number.as_i64().and_then(|n| i32::try_from(n).ok()) {
            Some(number) => {
                out.push(INT);
                out.extend(number.to_le_bytes());
            }
            None => {
                out.push(DOUBLE);
                out.extend(number.as_f64().unwrap_or(f64::NAN).to_le_bytes());
            }
        },
        Value::String(text) if text.is_empty() => out.push(EMPTY_STRING),
        Value::String(text) => {
            out.push(STRING);
            write_text(out, text);
        }
        Value::Array(items) => {
            out.push(ARRAY);
            word(out, items.len() as u32);
            for (index, item) in items.iter().enumerate() {
                word(out, index as u32);
                write_value(out, item);
            }
            word(out, END);
        }
        Value::Object(fields) => {
            out.push(OBJECT);
            for (name, item) in fields {
                write_text(out, name);
                write_value(out, item);
            }
            word(out, END);
        }
    }
}

pub(super) fn decode(data: &[u8]) -> Option<Value> {
    let mut reader = Reader {
        data: data.iter().copied().collect(),
        pool: Vec::new(),
    };
    reader.word().filter(|version| *version >= CLONE_VERSION)?;
    reader.value(0)
}

struct Reader {
    data: VecDeque<u8>,
    /// Strings already written; later ones name them by their place here.
    pool: Vec<String>,
}

impl Reader {
    fn byte(&mut self) -> Option<u8> {
        self.data.pop_front()
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        for slot in &mut bytes {
            *slot = self.byte()?;
        }
        Some(bytes)
    }

    fn word(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    /// A string whose first word is already read.
    fn text(&mut self, first: u32) -> Option<String> {
        if first == POOLED {
            let index = match self.pool.len() {
                0..=0xff => usize::from(self.byte()?),
                0x100..=0xffff => usize::from(u16::from_le_bytes(self.bytes()?)),
                _ => self.word()? as usize,
            };
            return self.pool.get(index).cloned();
        }
        let length = (first & !LATIN1) as usize;
        let text = if first & LATIN1 != 0 {
            if length > self.data.len() {
                return None;
            }
            self.data.drain(..length).map(char::from).collect()
        } else {
            let mut units = Vec::new();
            for _ in 0..length {
                units.push(u16::from_le_bytes(self.bytes()?));
            }
            String::from_utf16_lossy(&units)
        };
        self.pool.push(text.clone());
        Some(text)
    }

    fn value(&mut self, depth: u8) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        Some(match self.byte()? {
            ARRAY => {
                self.word()?;
                let mut items = Vec::new();
                while self.word()? != END {
                    items.push(self.value(depth + 1)?);
                }
                Value::Array(items)
            }
            OBJECT => {
                let mut fields = Map::new();
                loop {
                    let first = self.word()?;
                    if first == END {
                        break;
                    }
                    let name = self.text(first)?;
                    // A property set to `undefined` is one that is not there.
                    if self.data.front() == Some(&UNDEFINED) {
                        self.byte();
                        continue;
                    }
                    let item = self.value(depth + 1)?;
                    fields.insert(name, item);
                }
                Value::Object(fields)
            }
            UNDEFINED | NULL => Value::Null,
            INT => i32::from_le_bytes(self.bytes()?).into(),
            ZERO => 0.into(),
            ONE => 1.into(),
            FALSE => false.into(),
            TRUE => true.into(),
            DOUBLE => Value::Number(Number::from_f64(f64::from_le_bytes(self.bytes()?))?),
            STRING => {
                let first = self.word()?;
                Value::String(self.text(first)?)
            }
            EMPTY_STRING => Value::String(String::new()),
            _ => return None,
        })
    }
}

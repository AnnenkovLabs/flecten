//! Sends a long history in parts that fit into one message of the transport.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result, hash};
use fl_ports::CommandInput;
use indexmap::IndexMap;
use serde_json::Value;

use crate::MAX_IPC_LINE_BYTES;
use crate::timer::Timer;

/// Leaves room for what the answer has beside the page.
const PAGE_BYTES: usize = MAX_IPC_LINE_BYTES - 16_384;
const IDLE: Duration = Duration::from_secs(45);
const MAX_READERS: usize = 4;

/// Histories that are being read. Each stays as it was at its first page.
#[derive(Clone, Default)]
pub struct HistoryPages(Arc<Mutex<IndexMap<String, Reader>>>);

struct Reader {
    session_id: String,
    rest: History,
    _expiry: Timer,
}

struct History {
    metadata: JsonObject,
    events: Vec<Value>,
}

impl HistoryPages {
    /// Gives the history that `load` reads, an object with a list `events`. With `paged` in the
    /// command it is the first part, and `nextPage` in it is the `pageToken` for the next one.
    /// A token works once.
    pub async fn page(
        &self,
        input: &CommandInput,
        session_id: &str,
        load: BoxFuture<'_, Result<Value>>,
    ) -> Result<Value> {
        if !input.flag("paged")? {
            return load.await;
        }
        let history = if input.get("pageToken").is_some() {
            self.take(input.required("pageToken")?, session_id)?
        } else {
            History::of(load.await?)?
        };
        self.first_part(session_id, history)
    }

    fn take(&self, token: &str, session_id: &str) -> Result<History> {
        let mut readers = self.lock();
        let known = readers
            .get(token)
            .is_some_and(|reader| reader.session_id == session_id);
        let reader = if known {
            readers.shift_remove(token)
        } else {
            None
        };
        reader
            .map(|reader| reader.rest)
            .ok_or_else(|| Error::invalid("History page expired or unavailable"))
    }

    fn first_part(&self, session_id: &str, mut history: History) -> Result<Value> {
        let mut bytes = json_size(&history.metadata)? + 16;
        let mut end = 0;
        while let Some(event) = history.events.get(end) {
            bytes += json_size(event)? + 1;
            if bytes > PAGE_BYTES {
                break;
            }
            end += 1;
        }
        if end == 0 && bytes > PAGE_BYTES {
            return Err(Error::invalid(
                "A history entry exceeds the transport limit",
            ));
        }
        let rest = history.events.split_off(end);
        let mut page = history.metadata.clone();
        page.insert("events".into(), Value::Array(history.events));
        if !rest.is_empty() {
            let rest = History {
                metadata: history.metadata,
                events: rest,
            };
            page.insert(
                "nextPage".into(),
                Value::String(self.keep(session_id, rest)),
            );
        }
        Ok(Value::Object(page))
    }

    fn keep(&self, session_id: &str, rest: History) -> String {
        let token = hash::uuid();
        let (readers, expired) = (Arc::downgrade(&self.0), token.clone());
        let expire = move || {
            if let Some(readers) = readers.upgrade() {
                lock(&readers).shift_remove(&expired);
            }
        };
        let reader = Reader {
            session_id: session_id.into(),
            rest,
            _expiry: Timer::after("history page", IDLE, Box::new(expire)),
        };
        let mut readers = self.lock();
        if readers.len() >= MAX_READERS {
            readers.shift_remove_index(0);
        }
        readers.insert(token.clone(), reader);
        token
    }

    fn lock(&self) -> MutexGuard<'_, IndexMap<String, Reader>> {
        lock(&self.0)
    }
}

impl History {
    fn of(value: Value) -> Result<Self> {
        let Value::Object(mut metadata) = value else {
            return Err(Error::internal("A history is an object"));
        };
        let Some(Value::Array(events)) = metadata.shift_remove("events") else {
            return Err(Error::internal("A history has a list of events"));
        };
        Ok(Self { metadata, events })
    }
}

fn lock(readers: &Mutex<IndexMap<String, Reader>>) -> MutexGuard<'_, IndexMap<String, Reader>> {
    readers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Bytes of the JSON text, counted without building it.
fn json_size(value: &impl serde::Serialize) -> Result<usize> {
    struct Counter(usize);
    impl Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value)?;
    Ok(counter.0)
}

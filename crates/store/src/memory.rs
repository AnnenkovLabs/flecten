//! The memory of a project in `memory.json`. The model decides what a record says; the store keeps
//! identities, revisions and limits.

mod legacy;
mod mutations;
mod schema;

use std::fs::{self, File, Metadata};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use fl_base::fs::write_atomic_sync;
use fl_base::paths::{canonical_path, project_paths, resolve_from};
use fl_base::redact::Redactor;
use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, json, strings, task};
use fl_events::memory::{
    MemoryForget, MemoryReconciliation, MemoryReconciliationResult, MemoryRecord, MemoryWrite,
};
use fl_ports::MemoryPort;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::pages::KnownSecrets;
use schema::MemoryFile;
pub use schema::{
    MEMORY_ACTIVE_LIMIT, MEMORY_FILE_BYTES, MEMORY_HISTORY_LIMIT, MEMORY_RECORD_LIMIT,
    check_memory_key, check_memory_kind, check_memory_record, check_memory_write,
};

/// Stores of the same file take turns. Another process cannot get here: the lock of the project
/// lets only one core in.
static TURNS: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

/// Tells whether the file is still the one that was read.
#[derive(Debug, Clone, PartialEq)]
struct Fingerprint([i64; 4], u64);

struct Cached {
    fingerprint: Fingerprint,
    file: Arc<MemoryFile>,
}

struct State {
    path: PathBuf,
    max_records: usize,
    secrets: KnownSecrets,
    cache: Mutex<Option<Cached>>,
}

/// The saved memory of one project.
#[derive(Clone)]
pub struct MemoryStore(Arc<State>);

impl MemoryStore {
    /// The memory of the project in `cwd`. Known secrets never reach the file.
    pub fn new(cwd: &Path, secrets: KnownSecrets) -> Result<Self> {
        let cwd = canonical_path(cwd)?;
        let file = project_paths(&cwd).flecten.join("memory.json");
        Self::with_file(&cwd, &file, MEMORY_ACTIVE_LIMIT, secrets)
    }

    /// A store in another file with its own limit of active records.
    pub fn with_file(
        cwd: &Path,
        file: &Path,
        max_records: usize,
        secrets: KnownSecrets,
    ) -> Result<Self> {
        if !(1..=MEMORY_ACTIVE_LIMIT).contains(&max_records) {
            return Err(Error::invalid(format!(
                "Memory capacity must be between 1 and {MEMORY_ACTIVE_LIMIT}"
            )));
        }
        Ok(Self(Arc::new(State {
            path: canonical_path(&resolve_from(cwd, file))?,
            max_records,
            secrets,
            cache: Mutex::new(None),
        })))
    }

    /// Where the records are.
    pub fn path(&self) -> &Path {
        &self.0.path
    }

    fn in_turn<T: Send + 'static>(
        &self,
        work: impl FnOnce(&State) -> Result<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T>> {
        let state = Arc::clone(&self.0);
        let turn = TURNS.turn(&state.path.to_string_lossy(), &Abort::new());
        let run = async move {
            let turn = turn.await?;
            let work = move || {
                let _turn = turn;
                work(&state)
            };
            task::blocking("memory", Box::new(work)).await
        };
        task::detached("memory", Box::pin(run))
    }

    fn change(
        &self,
        mut input: MemoryReconciliation,
        invalid: &'static str,
    ) -> BoxFuture<'static, Result<MemoryReconciliationResult>> {
        self.in_turn(move |state| {
            let redactor = state.redactor();
            for draft in &mut input.save {
                *draft = redacted(&redactor, draft)?;
            }
            if !mutations::is_valid(&mut input) {
                return Err(Error::invalid(invalid));
            }
            let plan = mutations::reconcile(&*state.read()?, input, state.max_records)?;
            if let Some(file) = plan.file {
                state.commit(file)?;
            }
            Ok(plan.result)
        })
    }
}

impl MemoryPort for MemoryStore {
    fn list(&self) -> BoxFuture<'_, Result<Vec<MemoryRecord>>> {
        self.in_turn(|state| Ok(state.read()?.records.clone()))
    }

    fn put(&self, write: MemoryWrite) -> BoxFuture<'_, Result<MemoryRecord>> {
        let input = MemoryReconciliation {
            save: vec![write],
            forget: Vec::new(),
        };
        let invalid = "Invalid memory write: check fields and source evidence";
        let change = self.change(input, invalid);
        Box::pin(async move {
            let record = change.await?.saved.pop();
            record.ok_or_else(|| Error::internal("Memory save produced no record"))
        })
    }

    fn forget<'a>(
        &'a self,
        id: &'a str,
        expected_revision: u64,
    ) -> BoxFuture<'a, Result<MemoryRecord>> {
        let input = MemoryReconciliation {
            save: Vec::new(),
            forget: vec![MemoryForget {
                id: id.to_owned(),
                expected_revision,
            }],
        };
        let change = self.change(input, "Invalid memory revision");
        Box::pin(async move {
            let record = change.await?.forgotten.pop();
            record.ok_or_else(|| Error::internal("Memory forgetting produced no record"))
        })
    }

    fn reconcile(
        &self,
        change: MemoryReconciliation,
    ) -> BoxFuture<'_, Result<MemoryReconciliationResult>> {
        let invalid = "Invalid memory reconciliation: check all operations and evidence";
        self.change(change, invalid)
    }
}

/// The value with every secret masked.
fn redacted<T: Serialize + DeserializeOwned>(redactor: &Redactor, value: &T) -> Result<T> {
    let mut value = serde_json::to_value(value)?;
    redactor.value(&mut value);
    Ok(fl_base::json::from_value(value)?)
}

fn fingerprint(info: &Metadata) -> Result<Fingerprint> {
    if !info.is_file() || info.len() > MEMORY_FILE_BYTES {
        return Err(Error::invalid("Memory file exceeds its storage boundary"));
    }
    Ok(Fingerprint(identity(info), info.len()))
}

#[cfg(unix)]
fn identity(info: &Metadata) -> [i64; 4] {
    use std::os::unix::fs::MetadataExt;
    let nanos = |seconds: i64, nanos: i64| seconds.wrapping_mul(1_000_000_000).wrapping_add(nanos);
    [
        info.dev().cast_signed(),
        info.ino().cast_signed(),
        nanos(info.mtime(), info.mtime_nsec()),
        nanos(info.ctime(), info.ctime_nsec()),
    ]
}

#[cfg(not(unix))]
fn identity(info: &Metadata) -> [i64; 4] {
    let moment =
        |time: std::io::Result<std::time::SystemTime>| time.map_or(0, fl_base::time::epoch_ms);
    [moment(info.modified()), moment(info.created()), 0, 0]
}

impl State {
    fn redactor(&self) -> Redactor {
        Redactor::new(&(self.secrets)())
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Option<Cached>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> Result<Arc<MemoryFile>> {
        let fail = |error| Error::file("read", &self.path, error);
        let mut cache = self.cache();
        let info = match fs::metadata(&self.path) {
            Ok(info) => info,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                *cache = None;
                return Ok(Arc::new(MemoryFile::empty()));
            }
            Err(error) => return Err(fail(error)),
        };
        let key = fingerprint(&info)?;
        if let Some(cached) = cache.as_ref().filter(|cached| cached.fingerprint == key) {
            return Ok(Arc::clone(&cached.file));
        }
        *cache = None;
        let mut file = File::open(&self.path).map_err(fail)?;
        let key = fingerprint(&file.metadata().map_err(fail)?)?;
        let mut bytes = Vec::new();
        let limit = MEMORY_FILE_BYTES + 1;
        file.by_ref()
            .take(limit)
            .read_to_end(&mut bytes)
            .map_err(fail)?;
        if fingerprint(&file.metadata().map_err(fail)?)? != key {
            return Err(Error::invalid(
                "Memory file changed while reading; retry the operation",
            ));
        }
        let text = strings::lossy(bytes);
        if let Ok(mut parsed) = json::parse_as::<MemoryFile>(&text)
            && parsed.check().is_ok()
        {
            let file = Arc::new(parsed);
            *cache = Some(Cached {
                fingerprint: key,
                file: Arc::clone(&file),
            });
            return Ok(file);
        }
        drop(cache);
        let value = json::parse(&text).map_err(|_| {
            Error::invalid("Memory file is corrupt; the original file was preserved")
        })?;
        let file = redacted(&self.redactor(), &legacy::migrated(value)?)?;
        self.commit(file.clone())?;
        Ok(Arc::new(file))
    }

    fn commit(&self, file: MemoryFile) -> Result<()> {
        let mut file: MemoryFile = redacted(&self.redactor(), &file)?;
        file.check().map_err(|_| {
            Error::invalid("Memory storage boundary exceeded; the original file was preserved")
        })?;
        let mut data = serde_json::to_vec(&file)?;
        while data.len() as u64 >= MEMORY_FILE_BYTES {
            if file.history.is_empty() {
                let message = "Memory file capacity reached; the original file was preserved";
                return Err(Error::invalid(message));
            }
            // The oldest replaced versions make room.
            file.history.drain(..file.history.len().div_ceil(4));
            data = serde_json::to_vec(&file)?;
        }
        data.push(b'\n');
        write_atomic_sync(&self.path, &data, Some(0o600))?;
        *self.cache() = None;
        Ok(())
    }
}

//! Cases shared by every project of this profile, with a readable copy Twin can walk.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use fl_base::fs::{read_bounded, write_atomic_sync};
use fl_base::paths::{home_dir, resolve};
use fl_base::{Abort, BoxFuture, Error, Result, codes, env, task, utf16};
use fl_proto::Validate;
use fl_proto_services::twin::TwinEntry;
use serde::{Deserialize, Serialize};

use crate::library_view::library_files;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_STALE: Duration = Duration::from_secs(15);
const LOCK_POLL: Duration = Duration::from_millis(25);

/// The cases and the digests of the messages they were learned from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TwinLibraryContent {
    pub entries: Vec<TwinEntry>,
    pub processed: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    entries: Vec<TwinEntry>,
    processed: Vec<String>,
}

fn invalid(what: impl std::fmt::Display) -> Error {
    Error::invalid(format!("Twin library is not valid: {what}"))
}

impl Stored {
    fn checked(mut self) -> Result<Self> {
        if self.version != 1 {
            return Err(invalid("unknown version"));
        }
        self.entries.validate("entries").map_err(invalid)?;
        if self.processed.len() > 50_000 || self.processed.iter().any(|d| utf16::len(d) > 64) {
            return Err(invalid("processed"));
        }
        Ok(self)
    }

    fn content(self) -> TwinLibraryContent {
        TwinLibraryContent {
            entries: self.entries,
            processed: self.processed,
        }
    }
}

/// One person has one Twin, so the library lives in the profile and not in a project.
pub fn twin_home(home: Option<&Path>) -> PathBuf {
    let named = |suffix| {
        env::product(suffix)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    if let Some(folder) = named("TWIN_HOME") {
        return resolve(Path::new(&folder));
    }
    if let Some(state) = named("STATE_DIR") {
        return resolve(Path::new(&state)).join("twin");
    }
    if let Some(home) = home {
        return home.join(".flecten").join("twin");
    }
    named("PROFILE")
        .map_or_else(|| home_dir().join(".flecten"), PathBuf::from)
        .join("twin")
}

type Stamp = (Option<SystemTime>, u64);

fn stamp(info: &fs::Metadata) -> Stamp {
    (info.modified().ok(), info.len())
}

/// A change of the whole content, made under the lock.
pub type LibraryChange = Box<dyn FnOnce(TwinLibraryContent) -> Result<TwinLibraryContent> + Send>;

/// The lock is a folder, which the system creates for one process only.
struct Lock(PathBuf);

impl Lock {
    fn acquire(path: PathBuf, abort: &Abort) -> Result<Self> {
        let deadline = Instant::now() + LOCK_WAIT;
        loop {
            abort.check()?;
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(Error::file("lock", &path, error)),
            }
            let age = fs::metadata(&path)
                .and_then(|info| info.modified())
                .ok()
                .and_then(|at| at.elapsed().ok());
            if age.is_some_and(|age| age > LOCK_STALE) {
                let _ = fs::remove_dir_all(&path);
                continue;
            }
            if Instant::now() > deadline {
                return Err(Error::new(
                    codes::FILE_LOCKED,
                    "Twin library is busy in another project. Try again in a moment.",
                ));
            }
            thread::sleep(LOCK_POLL);
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(path)
        .map_err(|error| Error::file("create", path, error))
}

/// Removes the files under `folder` that the library no longer has.
fn prune(root: &Path, folder: &Path, keep: &dyn Fn(&str) -> bool) -> Result<()> {
    let failed = |error| Error::file("read", folder, error);
    for item in fs::read_dir(folder).map_err(failed)? {
        let item = item.map_err(failed)?;
        let kind = item.file_type().map_err(failed)?;
        let path = item.path();
        if kind.is_dir() {
            prune(root, &path, keep)?;
        } else if kind.is_file() {
            let relative: Vec<_> = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .iter()
                .map(|part| part.to_string_lossy())
                .collect();
            if !keep(&relative.join("/")) {
                fs::remove_file(&path).map_err(|error| Error::file("remove", &path, error))?;
            }
        }
    }
    Ok(())
}

/// The shared library of one profile.
#[derive(Clone)]
pub struct TwinLibrary {
    /// Where the readable copy is.
    pub folder: PathBuf,
    path: PathBuf,
    lock: PathBuf,
    stamp: Arc<Mutex<Option<Stamp>>>,
}

impl TwinLibrary {
    /// The library kept in `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            path: root.join("library.json"),
            lock: root.join("library.lock"),
            folder: root.join("library"),
            stamp: Arc::default(),
        }
    }

    fn remember(&self, info: &fs::Metadata) {
        *self.stamp.lock().unwrap_or_else(PoisonError::into_inner) = Some(stamp(info));
    }

    pub(crate) fn read_now(&self) -> Result<TwinLibraryContent> {
        let info = match fs::metadata(&self.path) {
            Ok(info) => info,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Default::default()),
            Err(error) => return Err(Error::file("read", &self.path, error)),
        };
        if !info.is_file() || info.len() > MAX_BYTES {
            return Err(Error::new(
                codes::TOO_LARGE,
                "Twin library exceeds its storage boundary",
            ));
        }
        self.remember(&info);
        let stored: Stored =
            fl_base::json::from_slice(&read_bounded(&self.path, MAX_BYTES)?).map_err(invalid)?;
        Ok(stored.checked()?.content())
    }

    pub(crate) fn update_now(
        &self,
        change: LibraryChange,
        abort: &Abort,
    ) -> Result<TwinLibraryContent> {
        private_dir(self.path.parent().unwrap_or(&self.path))?;
        let _lock = Lock::acquire(self.lock.clone(), abort)?;
        let next = change(self.read_now()?)?;
        let stored = Stored {
            version: 1,
            entries: next.entries,
            processed: next.processed,
        }
        .checked()?;
        let mut text = serde_json::to_vec(&stored).map_err(invalid)?;
        text.push(b'\n');
        abort.check()?;
        write_atomic_sync(&self.path, &text, Some(0o600))?;
        if let Ok(info) = fs::metadata(&self.path) {
            self.remember(&info);
        }
        self.publish_now(&stored.entries)?;
        Ok(stored.content())
    }

    /// Mirrors the entries as Markdown. The JSON stays the only source of truth.
    pub(crate) fn publish_now(&self, entries: &[TwinEntry]) -> Result<()> {
        private_dir(&self.folder)?;
        let files = library_files(entries);
        prune(&self.folder, &self.folder, &|name| files.contains_key(name))?;
        for (name, content) in &files {
            let path = self.folder.join(name);
            if fs::read(&path).is_ok_and(|old| old == content.as_bytes()) {
                continue;
            }
            write_atomic_sync(&path, content.as_bytes(), Some(0o600))?;
        }
        Ok(())
    }

    /// The saved content; empty when nothing was saved yet.
    pub fn read(&self) -> BoxFuture<'static, Result<TwinLibraryContent>> {
        let library = self.clone();
        task::blocking("read twin library", Box::new(move || library.read_now()))
    }

    /// The content another project saved since the last read, or nothing when nothing moved.
    pub fn changed(&self) -> BoxFuture<'static, Result<Option<TwinLibraryContent>>> {
        let library = self.clone();
        task::blocking(
            "check twin library",
            Box::new(move || {
                let Ok(info) = fs::metadata(&library.path) else {
                    return Ok(None);
                };
                let seen = *library.stamp.lock().unwrap_or_else(PoisonError::into_inner);
                if seen == Some(stamp(&info)) {
                    return Ok(None);
                }
                library.read_now().map(Some)
            }),
        )
    }

    /// Reads, changes and replaces under a lock: two projects never overwrite each other's cases.
    pub fn update(
        &self,
        change: LibraryChange,
        abort: Abort,
    ) -> BoxFuture<'static, Result<TwinLibraryContent>> {
        let library = self.clone();
        task::blocking(
            "update twin library",
            Box::new(move || library.update_now(change, &abort)),
        )
    }
}

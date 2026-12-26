//! API keys: in the system keychain, else in `secrets.json` of the project state.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use fl_base::fs::{FileLock, write_atomic};
use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result};
use futures_util::StreamExt;
use indexmap::IndexMap;
use serde_json::Value;

use crate::keychain;

/// Secret name to stored value.
pub type Secrets = IndexMap<String, String>;

const SERVICE: &str = "flecten";
const LEGACY_SERVICE: &str = "liquid-harness";
const CONCURRENCY: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretBackend {
    Keychain,
    File,
}

/// The forced backend and the detected one.
static BACKEND: Mutex<(Option<SecretBackend>, Option<SecretBackend>)> = Mutex::new((None, None));
static WRITES: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

/// Forces a backend, or returns to detection with `None`.
pub fn set_secret_backend(backend: Option<SecretBackend>) {
    *BACKEND.lock().unwrap_or_else(PoisonError::into_inner) = (backend, None);
}

/// Where keys are stored on this machine.
pub fn secret_backend() -> SecretBackend {
    let mut state = BACKEND.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(backend) = state.0.or(state.1) {
        return backend;
    }
    let tool = if cfg!(target_os = "linux") {
        Some("secret-tool")
    } else if cfg!(target_os = "macos") {
        Some("security")
    } else {
        None
    };
    let backend = match fl_base::env::product("SECRET_BACKEND").as_deref() {
        Some("file") => SecretBackend::File,
        Some("keychain") => SecretBackend::Keychain,
        _ if tool.and_then(fl_base::env::which).is_some() => SecretBackend::Keychain,
        _ => SecretBackend::File,
    };
    state.1 = Some(backend);
    backend
}

/// The file that holds keys when the keychain does not.
pub fn secrets_path(cwd: &Path) -> PathBuf {
    fl_base::paths::project_paths(cwd)
        .flecten
        .join("secrets.json")
}

/// The keychain account: the project, so two projects never share a key.
fn account(cwd: &Path, name: &str) -> String {
    let project = fl_base::paths::resolve(cwd);
    let project = fl_base::paths::real_path(&project).unwrap_or(project);
    let hash = fl_base::hash::sha256_hex(project.to_string_lossy().as_bytes());
    format!("{hash}:{name}")
}

/// A missing file is empty; one that cannot be read or parsed is an error, never empty.
fn read_file(path: &Path) -> Result<Secrets> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Secrets::new()),
        Err(error) => return Err(Error::file("read", path, error)),
    };
    let Ok(Value::Object(object)) = serde_json::from_str(&text) else {
        return Err(Error::invalid(format!("cannot parse {}", path.display())));
    };
    let entries = object.into_iter().filter_map(|(key, value)| match value {
        Value::String(value) if !value.is_empty() => Some((key, value)),
        _ => None,
    });
    Ok(entries.collect())
}

type Lookup = BoxFuture<'static, Option<(String, String)>>;

fn look_up(key: String, name: String, in_primary: bool, in_legacy: bool) -> Lookup {
    Box::pin(async move {
        let mut value = None;
        if in_primary {
            value = keychain::get(SERVICE, &key).await;
        }
        if value.is_none() && in_legacy {
            value = keychain::get(LEGACY_SERVICE, &key).await;
        }
        value.map(|value| (name, value))
    })
}

/// The keys of `names`, and everything the file holds.
pub fn load_secrets(cwd: &Path, names: Vec<String>) -> BoxFuture<'static, Secrets> {
    let cwd = cwd.to_owned();
    Box::pin(async move {
        // A broken file must not keep the app from starting; only writing refuses it.
        let mut output = read_file(&secrets_path(&cwd)).unwrap_or_default();
        if secret_backend() != SecretBackend::Keychain || names.is_empty() {
            return output;
        }
        let (primary, legacy) = if names.len() > 2 {
            tokio::join!(keychain::index(SERVICE), keychain::index(LEGACY_SERVICE))
        } else {
            (None, None)
        };
        let lookups: Vec<Lookup> = names
            .into_iter()
            .map(|name| {
                let key = account(&cwd, &name);
                let in_primary = primary.as_ref().is_none_or(|keys| keys.contains(&key));
                let in_legacy = legacy.as_ref().is_none_or(|keys| keys.contains(&key));
                look_up(key, name, in_primary, in_legacy)
            })
            .collect();
        let found = futures_util::stream::iter(lookups).buffered(CONCURRENCY);
        output.extend(found.collect::<Vec<_>>().await.into_iter().flatten());
        output
    })
}

fn lock_path(cwd: &Path) -> PathBuf {
    let mut path = secrets_path(cwd).into_os_string();
    path.push(".lock");
    path.into()
}

/// Resolves when the writes started before this call are done.
pub fn wait_for_secret_writes(cwd: &Path) -> BoxFuture<'static, ()> {
    WRITES.settled(&lock_path(cwd).to_string_lossy())
}

async fn write(path: &Path, secrets: &Secrets) -> Result<()> {
    let mut text = serde_json::to_string_pretty(secrets)?;
    text.push('\n');
    write_atomic(path, text.into_bytes(), Some(0o600), &Abort::new()).await
}

/// True when the keychain holds every value now.
async fn store_in_keychain(cwd: &Path, secrets: &Secrets, deletes: &[String]) -> bool {
    for name in deletes {
        keychain::delete(SERVICE, &account(cwd, name)).await;
        keychain::delete(LEGACY_SERVICE, &account(cwd, name)).await;
    }
    let mut stored = true;
    for (name, value) in secrets {
        let key = account(cwd, name);
        if !keychain::set(SERVICE, &key, value).await {
            stored = false;
            // An older entry would win over the copy that now goes to the file.
            keychain::delete(SERVICE, &key).await;
        }
    }
    stored
}

/// Stores `secrets` and removes `deletes`.
pub fn save_secrets(
    cwd: &Path,
    secrets: Secrets,
    deletes: Vec<String>,
) -> BoxFuture<'static, Result<()>> {
    let cwd = cwd.to_owned();
    let lock = lock_path(&cwd);
    let turn = WRITES.turn(&lock.to_string_lossy(), &Abort::new());
    Box::pin(async move {
        let _turn = turn.await?;
        let path = secrets_path(&cwd);
        let _lock = FileLock::acquire(&lock, &Abort::new()).await?;
        let existing = read_file(&path);
        if secret_backend() == SecretBackend::Keychain
            && store_in_keychain(&cwd, &secrets, &deletes).await
        {
            // Nothing to take out of a broken file: it is left alone.
            let Ok(mut rest) = existing else {
                return Ok(());
            };
            rest.retain(|name, _| !secrets.contains_key(name) && !deletes.contains(name));
            if !rest.is_empty() {
                return write(&path, &rest).await;
            }
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    Err(Error::file("remove", &path, error))
                }
                _ => Ok(()),
            };
        }
        let mut merged = match existing {
            Ok(existing) => existing,
            Err(_) if secrets.is_empty() => return Ok(()),
            Err(error) => return Err(error),
        };
        if merged.is_empty() && secrets.is_empty() {
            return Ok(());
        }
        merged.extend(secrets);
        merged.retain(|name, _| !deletes.contains(name));
        write(&path, &merged).await
    })
}

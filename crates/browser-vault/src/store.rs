//! The encrypted file: reading it, changing it safely and opening it.

mod password;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use fl_base::fs::{FileLock, rename_with_retry, sync_directory, write_atomic};
use fl_base::hash::{hex, random_bytes};
use fl_base::{Abort, Code, Error, Result};
use fl_proto_services::browser::VaultKey;

use crate::data::{PlainFile, VaultData};
use crate::host::Host;
use crate::items::from_plain_file;
use crate::key_store::{load_key, store_key};
use crate::seal::{Envelope, Header, Key, seal, unseal};

use password::wrapped;

/// The person's password locked the vault; `Library::unlock` opens it.
pub const VAULT_LOCKED: Code = Code::new("vault_locked");

const MINUTE_MS: i64 = 60_000;

/// The key in memory, with the last time the vault was used.
struct Held {
    key_id: String,
    key: Key,
    used: i64,
}

pub(crate) struct Store {
    dir: PathBuf,
    path: PathBuf,
    host: Host,
    held: Mutex<Option<Held>>,
}

enum Found {
    Nothing,
    /// The unencrypted file of the first version.
    Plain(PlainFile),
    Sealed(Box<VaultData>, Header),
    /// No vault, or one that was changed from outside.
    Broken,
}

struct Loaded {
    data: VaultData,
    /// Nothing until the vault is first written in the encrypted form.
    header: Option<Header>,
    is_plain: bool,
}

type Change<T> = Box<dyn FnOnce(&mut VaultData) -> Result<T> + Send>;

impl Store {
    pub fn new(dir: &Path, host: Host) -> Self {
        let (dir, path) = (dir.to_owned(), dir.join("logins.json"));
        Self {
            dir,
            path,
            host,
            held: Mutex::new(None),
        }
    }

    fn held(&self) -> MutexGuard<'_, Option<Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hold(&self, key_id: &str, key: Key) {
        let used = (self.host.now)();
        *self.held() = Some(Held {
            key_id: key_id.to_owned(),
            key,
            used,
        });
    }

    /// The key in memory, unless the vault was left alone for too long.
    fn held_key(&self, header: &Header) -> Option<Key> {
        let mut held = self.held();
        let key = held.as_ref().filter(|held| held.key_id == header.key_id)?;
        let limit = i64::from(header.lock_after_minutes) * MINUTE_MS;
        if header.wrap.is_some() && limit > 0 && (self.host.now)() - key.used > limit {
            *held = None;
            return None;
        }
        Some(key.key)
    }

    async fn key_for(&self, header: &Header) -> Result<Key> {
        let key = match self.held_key(header) {
            Some(key) => key,
            None if header.key == VaultKey::Password => {
                return Err(Error::new(
                    VAULT_LOCKED,
                    "The saved logins are locked. The person can unlock them in the Flecten window.",
                ));
            }
            // Nothing is replaced or moved here: the keychain may only be closed for now.
            None => load_key(header.key, &self.dir, &header.key_id, &self.host)
                .await
                .ok_or_else(|| {
                    Error::invalid(
                        "The key of the saved logins is not available. Unlock the system keychain.",
                    )
                })?,
        };
        self.hold(&header.key_id, key);
        Ok(key)
    }

    /// The text of the file; nothing when there is none.
    fn text(&self) -> Result<Option<String>> {
        match std::fs::read(&self.path) {
            Ok(bytes) => Ok(Some(fl_base::strings::lossy(bytes))),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(Error::file("read", &self.path, error)),
        }
    }

    async fn find(&self) -> Result<Found> {
        let Some(text) = self.text()? else {
            return Ok(Found::Nothing);
        };
        let Some(envelope) = envelope(&text) else {
            let plain = fl_base::json::parse_as(&text);
            return Ok(plain.map_or(Found::Broken, Found::Plain));
        };
        let key = self.key_for(&envelope.header).await?;
        let data = unseal(&envelope, &key).and_then(|text| fl_base::json::parse_as(&text).ok());
        Ok(data.map_or(Found::Broken, |data| Found::Sealed(data, envelope.header)))
    }

    /// Call it with the lock held: a broken file is moved aside, and in the meantime another process
    /// could have put a good one in its place.
    async fn load(&self) -> Result<Loaded> {
        let empty = Loaded {
            data: VaultData::default(),
            header: None,
            is_plain: false,
        };
        Ok(match self.find().await? {
            Found::Nothing => empty,
            Found::Plain(file) => Loaded {
                data: from_plain_file(file),
                is_plain: true,
                ..empty
            },
            Found::Sealed(data, header) => Loaded {
                data: *data,
                header: Some(header),
                ..empty
            },
            Found::Broken => {
                let name = format!("logins.broken-{}.json", fl_base::time::now_ms());
                rename_with_retry(&self.path, &self.dir.join(name))?;
                empty
            }
        })
    }

    async fn lock_file(&self) -> Result<FileLock> {
        FileLock::acquire(&self.dir.join("logins.lock"), &Abort::new()).await
    }

    /// Writes beside the file, reads it back, and only then takes its place.
    async fn write(&self, header: Header, key: &Key, plain: &str) -> Result<()> {
        let next = self.dir.join("logins.json.new");
        let text = serde_json::to_vec(&seal(header, key, plain)?)?;
        write_atomic(&next, text, Some(0o600), &Abort::new()).await?;
        let back =
            std::fs::read_to_string(&next).map_err(|error| Error::file("read", &next, error))?;
        if envelope(&back)
            .and_then(|back| unseal(&back, key))
            .as_deref()
            != Some(plain)
        {
            return Err(Error::internal("The saved logins could not be written."));
        }
        rename_with_retry(&next, &self.path)?;
        sync_directory(&self.dir)
    }

    async fn new_key(
        &self,
        lock_after_minutes: u32,
        password: Option<String>,
    ) -> Result<(Header, Key)> {
        let key: Key = random_bytes();
        let key_id = hex(&random_bytes::<8>());
        let (place, wrap) = match password {
            Some(password) => (VaultKey::Password, Some(wrapped(key, password).await?)),
            None => (store_key(&self.dir, &key_id, &key, &self.host).await?, None),
        };
        Ok((
            Header {
                key: place,
                key_id,
                lock_after_minutes,
                wrap,
            },
            key,
        ))
    }

    pub async fn read(&self) -> Result<VaultData> {
        match self.find().await? {
            Found::Nothing => Ok(VaultData::default()),
            Found::Sealed(data, _) => Ok(*data),
            // An unencrypted file is taken over on first sight; its logins get their ids then.
            Found::Plain(_) | Found::Broken => self.update(Box::new(|data| Ok(data.clone()))).await,
        }
    }

    pub async fn update<T>(&self, change: Change<T>) -> Result<T> {
        // A keychain prompt may take long, so the key is fetched before the file is locked.
        self.find().await?;
        let _lock = self.lock_file().await?;
        let Loaded {
            mut data,
            header,
            is_plain,
        } = self.load().await?;
        let before = serde_json::to_string(&data)?;
        let result = change(&mut data)?;
        let after = serde_json::to_string(&data)?;
        if after == before && !is_plain {
            return Ok(result);
        }
        let (header, key) = match header {
            Some(header) => {
                let key = self.key_for(&header).await?;
                (header, key)
            }
            None => self.new_key(0, None).await?,
        };
        let key_id = header.key_id.clone();
        self.write(header, &key, &after).await?;
        self.hold(&key_id, key);
        Ok(result)
    }

    fn header(&self) -> Result<Option<Header>> {
        Ok(self
            .text()?
            .and_then(|text| envelope(&text))
            .map(|envelope| envelope.header))
    }
}

fn envelope(text: &str) -> Option<Envelope> {
    fl_base::json::parse_as(text)
        .ok()
        .filter(Envelope::is_valid)
}

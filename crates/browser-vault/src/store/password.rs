//! The password of the person that locks the vault.

use fl_base::{Error, Result, task};
use fl_proto_services::browser::{VaultKey, VaultPassword, VaultState};

use super::{Loaded, Store};
use crate::key_store::{delete_key, preferred_place};
use crate::seal::{Header, Key, Wrap, unwrap_key, wrap_key};

impl Store {
    async fn open(&self, header: &Header, wrap: &Wrap, password: String) -> Result<()> {
        let wrap = wrap.clone();
        let work = Box::new(move || unwrap_key(&wrap, &password));
        let key = task::blocking("open the vault", work).await?;
        self.hold(
            &header.key_id,
            key.ok_or_else(|| Error::invalid("Wrong password."))?,
        );
        Ok(())
    }

    pub fn state(&self) -> Result<VaultState> {
        let header = self.header()?;
        let header = header.as_ref();
        let is_locked =
            |header: &Header| header.key == VaultKey::Password && self.held_key(header).is_none();
        Ok(VaultState {
            key: header.map_or_else(|| preferred_place(&self.host), |header| header.key),
            locked: header.is_some_and(is_locked),
            lock_after_minutes: header.map_or(0, |header| header.lock_after_minutes),
        })
    }

    pub fn lock(&self) {
        *self.held() = None;
    }

    pub async fn unlock(&self, password: String) -> Result<()> {
        if let Some(header) = self.header()?
            && let Some(wrap) = &header.wrap
        {
            self.open(&header, wrap, password).await?;
        }
        Ok(())
    }

    pub async fn change_password(&self, change: VaultPassword) -> Result<()> {
        // Even an open vault asks for the password before it is changed.
        if let Some(header) = self.header()?
            && let Some(wrap) = &header.wrap
        {
            self.open(&header, wrap, change.current.unwrap_or_default())
                .await?;
        }
        self.find().await?;
        let _lock = self.lock_file().await?;
        let Loaded {
            data, header: old, ..
        } = self.load().await?;
        let next = Some(change.next).filter(|next| !next.is_empty());
        let (header, key) = match &old {
            Some(old) if old.wrap.is_none() && next.is_none() => {
                let header = Header {
                    lock_after_minutes: change.lock_after_minutes,
                    ..old.clone()
                };
                (header, self.key_for(old).await?)
            }
            _ => self.new_key(change.lock_after_minutes, next).await?,
        };
        let key_id = header.key_id.clone();
        self.write(header, &key, &serde_json::to_string(&data)?)
            .await?;
        self.hold(&key_id, key);
        if let Some(old) = old.filter(|old| old.key_id != key_id) {
            delete_key(old.key, &self.dir, &old.key_id, &self.host).await;
        }
        Ok(())
    }
}

pub(super) async fn wrapped(key: Key, password: String) -> Result<Wrap> {
    task::blocking(
        "wrap the key of the vault",
        Box::new(move || wrap_key(&key, &password)),
    )
    .await
}

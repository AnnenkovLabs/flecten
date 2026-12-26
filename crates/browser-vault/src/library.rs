//! The password manager of one person, shared by all browsers of all chats.

mod person;

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use fl_base::time::now_ms;
use fl_base::{BoxFuture, Result};
use fl_proto_services::browser::{
    BrowserProfile, LoginDraft, LoginItem, LoginSecret, LoginSecretKind, LoginSite, LoginUse,
    MAIN_PROFILE, ProfileDraft,
};
use serde_json::Value;

use crate::cookie::{StorageState, StoredCookie, is_expired};
use crate::data::VaultData;
use crate::host::Host;
use crate::items::{
    ImportedPassword, SavedPassword, UsableLogin, add_password, find_item, items_for, list_items,
    remove_sites, reveal_item, save_item, use_items,
};
use crate::passkeys;
use crate::profiles::{all_jars, delete_profile, jar_mut, jar_of, list_profiles, save_profile};
use crate::session_state::{absorb_state, add_cookies, to_storage_state};
use crate::sites::{fold_sites, host_of, host_of_url, under_any};
use crate::store::{Store, VAULT_LOCKED};
use crate::totp::totp_code;

/// Every call but `state`, `lock` and `unlock` needs the vault open; a locked one gives an error
/// with the code `VAULT_LOCKED`. A profile is named by its id, and `None` is the main one.
#[derive(Clone)]
pub struct Library(Arc<Store>);

type Work<T> = BoxFuture<'static, Result<T>>;

impl Library {
    /// The vault in this folder. Nothing is read or made before the first call.
    pub fn new(dir: &Path, host: Host) -> Self {
        Self(Arc::new(Store::new(dir, host)))
    }

    fn read<T: Send + 'static>(
        &self,
        take: impl FnOnce(VaultData) -> Result<T> + Send + 'static,
    ) -> Work<T> {
        let store = Arc::clone(&self.0);
        Box::pin(async move { take(store.read().await?) })
    }

    fn update<T: Send + 'static>(
        &self,
        change: impl FnOnce(&mut VaultData) -> Result<T> + Send + 'static,
    ) -> Work<T> {
        let store = Arc::clone(&self.0);
        Box::pin(async move { store.update(Box::new(change)).await })
    }

    /// The sign-ins a new browser starts with.
    pub fn storage_state(&self, profile: Option<String>) -> Work<StorageState> {
        self.read(move |data| Ok(to_storage_state(jar_of(&data, profile.as_deref())?)))
    }

    /// Takes over what changed in a browser since it was seeded. A browser may still close after its
    /// profile was deleted; nothing of it is kept then.
    pub fn absorb(
        &self,
        current: StorageState,
        seeded: StorageState,
        profile: Option<String>,
    ) -> Work<()> {
        self.update(move |data| {
            if let Ok(jar) = jar_mut(data, profile.as_deref()) {
                absorb_state(jar, current, seeded);
            }
            Ok(())
        })
    }

    pub fn add(
        &self,
        cookies: Vec<StoredCookie>,
        passwords: Vec<ImportedPassword>,
        profile: Option<String>,
    ) -> Work<()> {
        self.update(move |data| {
            add_cookies(jar_mut(data, profile.as_deref())?, cookies);
            for entry in &passwords {
                add_password(data, entry, profile.as_deref());
            }
            Ok(())
        })
    }

    /// The main one first, its name empty.
    pub fn profiles(&self) -> Work<Vec<BrowserProfile>> {
        self.read(|data| Ok(list_profiles(&data)))
    }

    pub fn save_profile(&self, draft: ProfileDraft) -> Work<BrowserProfile> {
        self.update(move |data| save_profile(data, &draft))
    }

    pub fn delete_profile(&self, id: String) -> Work<()> {
        self.update(move |data| delete_profile(data, &id))
    }

    /// The profile this project used last, else the main one.
    pub fn profile_for(&self, project: String) -> Work<String> {
        self.read(move |mut data| {
            let used = data.projects.swap_remove(&project);
            Ok(used.unwrap_or_else(|| MAIN_PROFILE.to_owned()))
        })
    }

    pub fn remember_profile(&self, project: String, id: String) -> Work<()> {
        self.update(move |data| {
            jar_of(data, Some(&id))?;
            if id == MAIN_PROFILE {
                data.projects.shift_remove(&project);
            } else {
                data.projects.insert(project, id);
            }
            Ok(())
        })
    }

    /// Passwords the agent may use on exactly this host or on a parent domain of it.
    pub fn passwords_for(&self, host: String) -> Work<Vec<SavedPassword>> {
        self.read(move |data| {
            let found = items_for(&data, &host)
                .into_iter()
                .filter_map(|(at, site)| {
                    let item = &data.items[at];
                    let password = item
                        .password
                        .clone()
                        .filter(|password| !password.is_empty())?;
                    let username = item.username.clone();
                    (item.use_ != LoginUse::Never).then_some(SavedPassword {
                        site,
                        username,
                        password,
                    })
                });
            Ok(found.collect())
        })
    }

    /// Every site with something saved, in all profiles.
    pub fn sites(&self) -> Work<Vec<LoginSite>> {
        self.read(|data| {
            let cookies = all_jars(&data).flat_map(|jar| &jar.cookies);
            let cookies = cookies.filter(|cookie| !is_expired(cookie.expires));
            let cookies: Vec<String> = cookies.map(|cookie| host_of(&cookie.domain)).collect();
            let has_password = data.items.iter().filter(|item| {
                item.password
                    .as_deref()
                    .is_some_and(|password| !password.is_empty())
            });
            let passwords: Vec<String> = has_password.flat_map(|item| item.sites.clone()).collect();
            // A site signed in by passkey or local storage alone must be listed to be removable.
            let storage = all_jars(&data).flat_map(|jar| &jar.storage);
            let storage = storage.filter_map(|item| host_of_url(&item.origin));
            let others: HashSet<String> = data
                .items
                .iter()
                .flat_map(|item| item.sites.clone())
                .chain(storage)
                .collect();
            let others: Vec<String> = others.into_iter().collect();
            Ok(fold_sites(&cookies, &passwords, &others))
        })
    }

    /// Forgets everything saved for these sites, in all profiles.
    pub fn remove(&self, sites: Vec<String>) -> Work<()> {
        self.update(move |data| {
            let others = data.profiles.iter_mut().map(|profile| &mut profile.jar);
            for jar in std::iter::once(&mut data.main).chain(others) {
                jar.cookies
                    .retain(|cookie| under_any(&host_of(&cookie.domain), &sites).is_none());
                jar.storage.retain(|item| {
                    host_of_url(&item.origin).is_none_or(|host| under_any(&host, &sites).is_none())
                });
            }
            remove_sites(data, &sites);
            Ok(())
        })
    }

    /// Whether the person has answered the first offer to import logins.
    pub fn offered(&self) -> Work<bool> {
        let read = self.read(|data| Ok(data.offered));
        Box::pin(async move {
            match read.await {
                // Who locked the vault has seen it; there is nothing left to offer.
                Err(error) if error.code == VAULT_LOCKED => Ok(true),
                result => result,
            }
        })
    }

    pub fn mark_offered(&self) -> Work<()> {
        self.update(|data| {
            data.offered = true;
            Ok(())
        })
    }

    /// The logins whose title, username or site has the text `find`; all of them for an empty one.
    pub fn logins(&self, find: String) -> Work<Vec<LoginItem>> {
        self.read(move |data| Ok(list_items(&data, &find)))
    }

    pub fn save_login(&self, draft: LoginDraft) -> Work<LoginItem> {
        self.update(move |data| save_item(data, draft))
    }

    pub fn delete_logins(&self, ids: Vec<String>) -> Work<()> {
        self.update(move |data| {
            data.items.retain(|item| !ids.contains(&item.id));
            Ok(())
        })
    }

    pub fn reveal(&self, id: String, what: LoginSecretKind) -> Work<LoginSecret> {
        self.read(move |data| reveal_item(find_item(&data, &id)?, what))
    }

    /// Logins for a host, secrets included unless the agent may never use them; marks them used.
    pub fn use_logins(&self, host: String, profile: Option<String>) -> Work<Vec<UsableLogin>> {
        self.update(move |data| Ok(use_items(data, &host, profile.as_deref())))
    }

    /// The one-time code of a login the agent may use.
    pub fn code(&self, id: String) -> Work<Option<LoginSecret>> {
        self.read(move |data| {
            let item = find_item(&data, &id)?;
            let totp = item.totp.as_ref().filter(|_| item.use_ != LoginUse::Never);
            totp.map(|totp| totp_code(totp, now_ms())).transpose()
        })
    }

    /// Answers `navigator.credentials.create`. The code of an error is the name of its
    /// `DOMException`.
    pub fn create_passkey(
        &self,
        options: Value,
        origin: String,
        profile: Option<String>,
    ) -> Work<Value> {
        self.update(move |data| {
            passkeys::create_passkey(data, options, &origin, profile.as_deref())
        })
    }

    /// Answers `navigator.credentials.get`, with the passkey of one login or the one used last.
    pub fn sign_passkey(
        &self,
        options: Value,
        origin: String,
        login: Option<String>,
    ) -> Work<Value> {
        self.update(move |data| passkeys::sign_passkey(data, options, &origin, login.as_deref()))
    }
}

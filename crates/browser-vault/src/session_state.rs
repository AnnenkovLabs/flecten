//! Cookies and local storage: what a browser starts with and what comes back from it.

use indexmap::IndexMap;

use crate::cookie::{LocalStorageItem, OriginStorage, StorageState, StoredCookie, is_expired};
use crate::data::{Jar, StorageItem};

type Key = (String, String, String);

fn cookie_key(cookie: &StoredCookie) -> Key {
    (
        cookie.name.clone(),
        cookie.domain.clone(),
        cookie.path.clone(),
    )
}

fn item_key(item: &StorageItem) -> Key {
    (item.origin.clone(), item.name.clone(), String::new())
}

fn is_cookie_renewed(now: &StoredCookie, before: &StoredCookie) -> bool {
    now.value != before.value || now.expires > before.expires + 1.0
}

fn is_item_renewed(now: &StorageItem, before: &StorageItem) -> bool {
    now.value != before.value
}

fn keyed<T>(entries: impl IntoIterator<Item = T>, key: fn(&T) -> Key) -> IndexMap<Key, T> {
    entries
        .into_iter()
        .map(|entry| (key(&entry), entry))
        .collect()
}

/// Three-way merge: what this browser changed wins, what it never touched stays as it is.
fn merge<T>(
    stored: &mut Vec<T>,
    current: Vec<T>,
    seeded: Vec<T>,
    key: fn(&T) -> Key,
    is_renewed: fn(&T, &T) -> bool,
) {
    let mut result = keyed(std::mem::take(stored), key);
    let before = keyed(seeded, key);
    let now = keyed(current, key);
    for (id, old) in &before {
        // Signed out here. An entry another browser renewed meanwhile stays.
        if !now.contains_key(id) && result.get(id).is_some_and(|kept| !is_renewed(kept, old)) {
            result.shift_remove(id);
        }
    }
    for (id, entry) in now {
        if before.get(&id).is_none_or(|old| is_renewed(&entry, old)) {
            result.insert(id, entry);
        }
    }
    *stored = result.into_values().collect();
}

fn plain(cookies: Vec<StoredCookie>) -> Vec<StoredCookie> {
    let kept = cookies
        .into_iter()
        .filter(|cookie| !cookie.is_partitioned());
    kept.map(|cookie| StoredCookie {
        partition_key: None,
        ..cookie
    })
    .collect()
}

fn storage_items(origins: Vec<OriginStorage>) -> Vec<StorageItem> {
    let items = origins.into_iter().flat_map(
        |OriginStorage {
             origin,
             local_storage,
         }| {
            let item = move |LocalStorageItem { name, value }| StorageItem {
                origin: origin.clone(),
                name,
                value,
            };
            local_storage.into_iter().map(item)
        },
    );
    items.collect()
}

pub(crate) fn to_storage_state(jar: &Jar) -> StorageState {
    let mut origins: IndexMap<&str, Vec<LocalStorageItem>> = IndexMap::new();
    for StorageItem {
        origin,
        name,
        value,
    } in &jar.storage
    {
        let item = LocalStorageItem {
            name: name.clone(),
            value: value.clone(),
        };
        origins.entry(origin).or_default().push(item);
    }
    let cookies = jar
        .cookies
        .iter()
        .filter(|cookie| !is_expired(cookie.expires));
    let origin = |(origin, local_storage): (&str, _)| OriginStorage {
        origin: origin.to_owned(),
        local_storage,
    };
    StorageState {
        cookies: cookies.cloned().collect(),
        origins: origins.into_iter().map(origin).collect(),
    }
}

/// Takes over what changed in a browser since it was seeded: new and renewed entries are kept,
/// entries that were in `seeded` and are gone now were signed out of and are dropped.
pub(crate) fn absorb_state(jar: &mut Jar, current: StorageState, seeded: StorageState) {
    let cookies = (plain(current.cookies), plain(seeded.cookies));
    merge(
        &mut jar.cookies,
        cookies.0,
        cookies.1,
        cookie_key,
        is_cookie_renewed,
    );
    jar.cookies.retain(|cookie| !is_expired(cookie.expires));
    let storage = (
        storage_items(current.origins),
        storage_items(seeded.origins),
    );
    merge(
        &mut jar.storage,
        storage.0,
        storage.1,
        item_key,
        is_item_renewed,
    );
}

pub(crate) fn add_cookies(jar: &mut Jar, cookies: Vec<StoredCookie>) {
    let all = std::mem::take(&mut jar.cookies)
        .into_iter()
        .chain(plain(cookies));
    jar.cookies = keyed(all, cookie_key).into_values().collect();
}

//! Cookies and passwords of Chromium browsers.

use fl_base::Result;
use fl_base::hash::sha256;
use indexmap::IndexMap;

use super::chromium_keys::{Scheme, decrypt, scheme};
use super::database::{Row, read_database, table_rows, version};
use super::sources::{CHROMIUM_LOGIN_FILES, Profile, chromium_cookie_files};
use super::{Entry, KeySource, ProfileData};
use crate::cookie::{SameSite, StoredCookie, is_expired, usable_cookie};
use crate::host::System;
use crate::items::ImportedPassword;
use crate::sites::{host_of, host_of_url};

/// Seconds between 1601, where Chromium starts counting, and 1970.
const EPOCH_1601: f64 = 11_644_473_600.0;
const HASH: usize = 32;

fn cookie(row: &Row, version: u32, system: System) -> Option<Entry<StoredCookie>> {
    // Partitioned cookies are left out, see `StoredCookie::partition_key`.
    if !row.text("top_frame_site_key").is_empty() {
        return None;
    }
    let is_session = row.number("has_expires") == Some(0.0) || !row.is_set("expires_utc");
    let expires = match row.number("expires_utc") {
        Some(at) if !is_session => at / 1e6 - EPOCH_1601,
        _ => -1.0,
    };
    if is_expired(expires) {
        return None;
    }
    // Older versions name these columns without `is_`.
    let flag = |new: &str, old: &str| row.is_set(if row.has(new) { new } else { old });
    let cookie = StoredCookie {
        name: row.text("name"),
        value: row.text("value"),
        domain: row.text("host_key"),
        path: row.text("path"),
        expires,
        http_only: flag("is_httponly", "httponly"),
        secure: flag("is_secure", "secure"),
        same_site: SameSite::from_stored(row.number("samesite").map(|number| number as i64)),
        partition_key: None,
    };
    let sealed = row.bytes("encrypted_value").to_vec();
    Some(Entry {
        host: host_of(&cookie.domain),
        needs_keys: scheme(&sealed, system) == Scheme::System,
        open: Box::new(move |keys| {
            let mut cookie = cookie.clone();
            if !sealed.is_empty() {
                let hash = sha256(cookie.domain.as_bytes());
                // Version 24 and later puts the hash of the host before the value.
                let accept = |mut plain: Vec<u8>| {
                    if version >= 24 {
                        plain = plain.strip_prefix(&hash[..HASH])?.to_vec();
                    }
                    String::from_utf8(plain).ok()
                };
                cookie.value = decrypt(&sealed, system, keys, &accept)?;
            }
            usable_cookie(cookie)
        }),
    })
}

fn password(row: &Row, system: System) -> Option<Entry<ImportedPassword>> {
    let host = host_of_url(&row.text("origin_url"))?;
    let sealed = row.bytes("password_value").to_vec();
    // Blocked sites and sign-ins through another provider have no password.
    if row.is_set("blacklisted_by_user") || sealed.is_empty() {
        return None;
    }
    let (site, username) = (host.clone(), row.text("username_value"));
    Some(Entry {
        host,
        needs_keys: scheme(&sealed, system) == Scheme::System,
        open: Box::new(move |keys| {
            let password = decrypt(&sealed, system, keys, &|plain| {
                String::from_utf8(plain).ok()
            })?;
            let (site, username) = (site.clone(), username.clone());
            let entry = ImportedPassword {
                site,
                username,
                password,
                ..ImportedPassword::default()
            };
            (!entry.password.is_empty()).then_some(entry)
        }),
    })
}

pub(super) fn read(profile: Profile, system: System) -> Result<ProfileData> {
    let mut cookies = Vec::new();
    for file in chromium_cookie_files(&profile.dir) {
        let found = read_database(&file, |database| {
            let columns = [
                "host_key",
                "name",
                "value",
                "encrypted_value",
                "path",
                "expires_utc",
            ];
            let rows = table_rows(database, "cookies", &columns)?;
            let version = version(database, "SELECT value FROM meta WHERE key = 'version'");
            Ok(rows
                .iter()
                .filter_map(|row| cookie(row, version, system))
                .collect())
        })?;
        if let Some(found) = found {
            cookies = found;
            break;
        }
    }
    let mut logins: IndexMap<(String, String), Row> = IndexMap::new();
    for file in CHROMIUM_LOGIN_FILES {
        let columns = ["origin_url", "username_value", "password_value"];
        let rows = read_database(&profile.dir.join(file), |database| {
            table_rows(database, "logins", &columns)
        })?;
        let keyed = |row: Row| ((row.text("origin_url"), row.text("username_value")), row);
        logins.extend(rows.into_iter().flatten().map(keyed));
    }
    let passwords = logins
        .values()
        .filter_map(|row| password(row, system))
        .collect();
    Ok(ProfileData {
        cookies,
        passwords,
        keys: KeySource::Chromium(profile),
    })
}

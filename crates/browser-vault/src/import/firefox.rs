//! Cookies and passwords of Firefox and its relatives.

use std::io::ErrorKind;
use std::path::Path;

use fl_base::strings::locale_compare;
use fl_base::{Error, Result};
use serde::Deserialize;

use super::database::{Row, first_value, read_database, table_rows, version};
use super::nss::{open_field, open_protected};
use super::sources::Profile;
use super::{Entry, KeySource, Keys, ProfileData};
use crate::cookie::{SameSite, StoredCookie, is_expired, usable_cookie};
use crate::items::ImportedPassword;
use crate::sites::{host_of, host_of_url};

const KEY_ID: [u8; 16] = [0xf8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

#[derive(Deserialize)]
struct Logins {
    logins: Vec<Login>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    hostname: String,
    encrypted_username: String,
    encrypted_password: String,
}

fn cookie(row: &Row, is_in_ms: bool) -> Option<Entry<StoredCookie>> {
    // Partitioned cookies are left out, see `StoredCookie::partition_key`.
    if row.text("originAttributes").contains("partitionKey=") {
        return None;
    }
    let expiry = row.number("expiry").filter(|expiry| *expiry > 0.0);
    let cookie = usable_cookie(StoredCookie {
        name: row.text("name"),
        value: row.text("value"),
        domain: row.text("host"),
        path: row.text("path"),
        expires: expiry.map_or(
            -1.0,
            |expiry| if is_in_ms { expiry / 1000.0 } else { expiry },
        ),
        http_only: row.is_set("isHttpOnly"),
        secure: row.is_set("isSecure"),
        same_site: SameSite::from_stored(row.number("sameSite").map(|number| number as i64)),
        partition_key: None,
    })?;
    (!is_expired(cookie.expires)).then(|| Entry {
        host: host_of(&cookie.domain),
        needs_keys: false,
        open: Box::new(move |_| Some(cookie.clone())),
    })
}

/// Master keys of the profile; none when a primary password protects them.
pub(super) fn master_keys(dir: &Path) -> Keys {
    let stored = read_database(&dir.join("key4.db"), |database| {
        let check = |column| {
            first_value(
                database,
                &format!("SELECT {column} FROM metaData WHERE id = 'password'"),
            )
        };
        Ok((
            check("item1"),
            check("item2"),
            table_rows(database, "nssPrivate", &["a11", "a102"])?,
        ))
    });
    let Ok(Some((Some(salt), Some(check), keys))) = stored else {
        return Keys::new();
    };
    let is_open =
        open_protected(&check, &salt, "").is_some_and(|check| check.starts_with(b"password-check"));
    let keys = keys
        .iter()
        .filter(|key| is_open && key.bytes("a102") == KEY_ID);
    keys.filter_map(|key| open_protected(key.bytes("a11"), &salt, ""))
        .collect()
}

fn password(login: Login) -> Option<Entry<ImportedPassword>> {
    let host = host_of_url(&login.hostname)?;
    let site = host.clone();
    Some(Entry {
        host,
        needs_keys: true,
        open: Box::new(move |keys| {
            // A wrong key can pass the padding check; it almost never also gives valid text.
            let field = |value: &str| {
                open_field(value, keys)?
                    .into_iter()
                    .find_map(|plain| String::from_utf8(plain).ok())
            };
            let username = field(&login.encrypted_username)?;
            let password =
                field(&login.encrypted_password).filter(|password| !password.is_empty())?;
            let site = site.clone();
            Some(ImportedPassword {
                site,
                username,
                password,
                ..ImportedPassword::default()
            })
        }),
    })
}

fn passwords(dir: &Path) -> Result<Vec<Entry<ImportedPassword>>> {
    let text = match std::fs::read(dir.join("logins.json")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        text => text.unwrap_or_default(),
    };
    // The message of the parser could quote the file.
    let logins: Logins = fl_base::json::from_slice(&text)
        .map_err(|_| Error::invalid("The saved logins of that Firefox profile cannot be read."))?;
    Ok(logins.logins.into_iter().filter_map(password).collect())
}

pub(super) fn read(profile: Profile) -> Result<ProfileData> {
    let cookies = read_database(&profile.dir.join("cookies.sqlite"), |database| {
        let mut rows = table_rows(
            database,
            "moz_cookies",
            &["name", "value", "host", "path", "expiry"],
        )?;
        // The default container comes last, so it wins over the same cookie of another one.
        rows.sort_by(|a, b| {
            locale_compare(&b.text("originAttributes"), &a.text("originAttributes"))
        });
        // From schema 16 on, expiry is in milliseconds.
        let is_in_ms = version(database, "PRAGMA user_version") >= 16;
        Ok(rows
            .iter()
            .filter_map(|row| cookie(row, is_in_ms))
            .collect())
    })?;
    let passwords = passwords(&profile.dir)?;
    Ok(ProfileData {
        cookies: cookies.unwrap_or_default(),
        passwords,
        keys: KeySource::Firefox(profile),
    })
}

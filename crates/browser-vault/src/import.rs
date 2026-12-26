//! Logins from the other browsers of this computer.

mod chromium;
mod chromium_keys;
mod database;
mod firefox;
mod locations;
mod nss;
mod sources;

use std::collections::HashSet;

use fl_base::{Abort, BoxFuture, Error, Result, task};
use fl_proto_services::browser::{LoginImportResult, LoginKind, LoginSite, LoginSource};

use crate::cookie::StoredCookie;
use crate::host::Host;
use crate::items::ImportedPassword;
use crate::library::Library;
use crate::password_file::read_password_file;
use crate::sites::{fold_sites, under_any};
use sources::Profile;

type Keys = Vec<Vec<u8>>;

type Open<T> = dyn Fn(&[Vec<u8>]) -> Option<T> + Send;

/// One stored login whose host is readable without a key.
struct Entry<T> {
    host: String,
    /// It can be opened only with the keys of the profile, which may ask the person.
    needs_keys: bool,
    /// Gives nothing when no key fits.
    open: Box<Open<T>>,
}

struct ProfileData {
    cookies: Vec<Entry<StoredCookie>>,
    passwords: Vec<Entry<ImportedPassword>>,
    keys: KeySource,
}

enum KeySource {
    Chromium(Profile),
    Firefox(Profile),
}

impl KeySource {
    async fn load(&self, host: &Host, abort: &Abort) -> Result<Keys> {
        match self {
            Self::Chromium(profile) => chromium_keys::system_keys(profile, host, abort).await,
            Self::Firefox(profile) => {
                let dir = profile.dir.clone();
                task::blocking(
                    "Firefox keys",
                    Box::new(move || Ok(firefox::master_keys(&dir))),
                )
                .await
            }
        }
    }
}

/// Installed browser profiles, most recently used first.
pub fn login_sources(host: Host) -> BoxFuture<'static, Result<Vec<LoginSource>>> {
    task::blocking(
        "browser profiles",
        Box::new(move || {
            let profiles = sources::profiles(&host)
                .into_iter()
                .map(|profile| profile.source);
            Ok(profiles.chain(sources::safari(&host)).collect())
        }),
    )
}

async fn profile_data(source: String, host: Host, abort: &Abort) -> Result<ProfileData> {
    abort.check()?;
    if source == sources::SAFARI {
        return Err(Error::invalid(
            "Safari lets no other program read its logins. Export the passwords to a file and import it.",
        ));
    }
    task::blocking(
        "read a browser profile",
        Box::new(move || {
            let profile = sources::profiles(&host)
                .into_iter()
                .find(|profile| profile.source.id == source);
            let profile = profile
                .ok_or_else(|| Error::invalid("That browser profile is gone. Choose again."))?;
            if profile.browser.is_firefox() {
                firefox::read(profile)
            } else {
                chromium::read(profile, host.system)
            }
        }),
    )
    .await
}

/// What the profile holds per site, without decrypting anything.
pub fn login_sites(
    source: String,
    abort: Abort,
    host: Host,
) -> BoxFuture<'static, Result<Vec<LoginSite>>> {
    Box::pin(async move {
        let data = profile_data(source, host, &abort).await?;
        let cookies: Vec<String> = data.cookies.into_iter().map(|entry| entry.host).collect();
        let passwords: Vec<String> = data.passwords.into_iter().map(|entry| entry.host).collect();
        Ok(fold_sites(&cookies, &passwords, &[]))
    })
}

pub struct ImportRequest {
    /// The id of a `LoginSource`.
    pub source: String,
    pub sites: Vec<String>,
    pub kinds: Vec<LoginKind>,
    /// The profile here that gets the sign-ins and the new logins.
    pub profile: Option<String>,
}

#[derive(Default)]
struct Opener {
    keys: Option<Keys>,
    imported: HashSet<String>,
    unreadable: usize,
}

impl Opener {
    async fn open<T>(
        &mut self,
        entries: Vec<Entry<T>>,
        sites: &[String],
        source: &KeySource,
        host: &Host,
        abort: &Abort,
    ) -> Result<Vec<T>> {
        let mut opened = Vec::new();
        for entry in entries {
            // The site itself or a parent of the host was chosen, as the list folds them.
            let Some(site) = under_any(&entry.host, sites) else {
                continue;
            };
            abort.check()?;
            // The system is asked for a key only when an entry needs it, and only once.
            if entry.needs_keys && self.keys.is_none() {
                self.keys = Some(source.load(host, abort).await?);
            }
            match (entry.open)(self.keys.as_deref().unwrap_or_default()) {
                Some(value) => {
                    opened.push(value);
                    self.imported.insert(site.clone());
                }
                None => self.unreadable += 1,
            }
        }
        Ok(opened)
    }
}

pub fn import_logins(
    vault: Library,
    request: ImportRequest,
    abort: Abort,
    host: Host,
) -> BoxFuture<'static, Result<LoginImportResult>> {
    Box::pin(async move {
        let ImportRequest {
            source,
            sites,
            kinds,
            profile,
        } = request;
        let data = profile_data(source, host.clone(), &abort).await?;
        let mut opener = Opener::default();
        let mut cookies = Vec::new();
        if kinds.contains(&LoginKind::Cookies) {
            cookies = opener
                .open(data.cookies, &sites, &data.keys, &host, &abort)
                .await?;
        }
        let mut passwords = Vec::new();
        if kinds.contains(&LoginKind::Passwords) {
            passwords = opener
                .open(data.passwords, &sites, &data.keys, &host, &abort)
                .await?;
        }
        abort.check()?;
        let result = LoginImportResult {
            sites: opener.imported.len(),
            cookies: cookies.len(),
            passwords: passwords.len(),
            unreadable: opener.unreadable,
        };
        vault.add(cookies, passwords, profile).await?;
        Ok(result)
    })
}

/// The CSV file that browsers and password managers export.
pub fn import_password_file(
    vault: Library,
    text: &str,
) -> BoxFuture<'static, Result<LoginImportResult>> {
    let read = read_password_file(text);
    Box::pin(async move {
        let (passwords, unreadable) = read?;
        let sites: HashSet<&String> = passwords.iter().map(|entry| &entry.site).collect();
        let result = LoginImportResult {
            sites: sites.len(),
            cookies: 0,
            passwords: passwords.len(),
            unreadable,
        };
        vault.add(Vec::new(), passwords, None).await?;
        Ok(result)
    })
}

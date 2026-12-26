//! The logins of the vault.

mod usable;

use std::collections::{HashMap, HashSet};

use fl_base::strings::{locale_compare, trim};
use fl_base::time::now_ms;
use fl_base::{Error, Result, utf16};
use fl_proto_services::browser::{
    LoginDraft, LoginItem, LoginSecret, LoginSecretKind, LoginUse, MAIN_PROFILE,
};

use crate::data::{Item, Jar, PlainFile, VaultData};
use crate::health::is_weak;
use crate::profiles::jar_of;
use crate::sites::{host_of_url, under_any};
use crate::totp::{parse_totp, totp_code};

pub use usable::{UsableLogin, UsablePasskey};
pub(crate) use usable::{items_for, use_items};

/// Earlier passwords that a login keeps.
const HISTORY: usize = 10;

/// A password with the host it belongs to, without `www.`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPassword {
    pub site: String,
    pub username: String,
    pub password: String,
}

/// A password as another program hands it over. Empty fields are absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportedPassword {
    pub site: String,
    pub username: String,
    pub password: String,
    pub title: String,
    pub notes: String,
    pub code: String,
}

pub(crate) fn new_item(
    title: &str,
    sites: Vec<String>,
    username: &str,
    profile: Option<&str>,
) -> Item {
    let now = now_ms();
    Item {
        id: fl_base::hash::uuid(),
        title: title.to_owned(),
        sites,
        username: username.to_owned(),
        password: None,
        notes: String::new(),
        use_: LoginUse::Ask,
        totp: None,
        profile: profile
            .filter(|profile| *profile != MAIN_PROFILE)
            .map(str::to_owned),
        previous: Vec::new(),
        passkeys: Vec::new(),
        created_at: now,
        changed_at: now,
        used_at: None,
    }
}

fn set_password(item: &mut Item, password: &str) {
    if item.password.as_deref() == Some(password) {
        return;
    }
    if let Some(old) = item
        .password
        .replace(password.to_owned())
        .filter(|old| !old.is_empty())
    {
        item.previous.insert(0, old);
        item.previous.truncate(HISTORY);
    }
    item.changed_at = now_ms();
}

/// The same site and username is the same login. A new one belongs to `profile` if not main.
pub(crate) fn add_password(data: &mut VaultData, entry: &ImportedPassword, profile: Option<&str>) {
    let username = entry.username.to_lowercase();
    let is_same =
        |item: &Item| item.sites.contains(&entry.site) && item.username.to_lowercase() == username;
    let at = data.items.iter().position(is_same).unwrap_or_else(|| {
        let title = if entry.title.is_empty() {
            &entry.site
        } else {
            &entry.title
        };
        data.items.push(new_item(
            title,
            vec![entry.site.clone()],
            &entry.username,
            profile,
        ));
        data.items.len() - 1
    });
    let item = &mut data.items[at];
    set_password(item, &entry.password);
    // A key another program kept in a form that cannot be read is left out.
    if let Some(totp) = Some(&entry.code)
        .filter(|code| !code.is_empty())
        .and_then(|code| parse_totp(code).ok())
    {
        item.totp = Some(totp);
    }
    if !entry.notes.is_empty() {
        item.notes.clone_from(&entry.notes);
    }
}

pub(crate) fn from_plain_file(plain: PlainFile) -> VaultData {
    let mut data = VaultData {
        main: Jar {
            cookies: plain.cookies,
            storage: plain.storage,
        },
        offered: plain.offered,
        ..VaultData::default()
    };
    for entry in plain.passwords {
        let entry = ImportedPassword {
            site: entry.site,
            username: entry.username,
            password: entry.password,
            ..ImportedPassword::default()
        };
        add_password(&mut data, &entry, None);
    }
    data
}

pub(crate) fn find_item<'a>(data: &'a VaultData, id: &str) -> Result<&'a Item> {
    data.items
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(gone)
}

fn gone() -> Error {
    Error::invalid("That login no longer exists.")
}

fn view(item: &Item, uses: &HashMap<&str, usize>) -> LoginItem {
    let password = item
        .password
        .as_deref()
        .filter(|password| !password.is_empty());
    LoginItem {
        id: item.id.clone(),
        title: utf16::head(&item.title, 200).to_owned(),
        sites: item.sites.iter().take(50).cloned().collect(),
        username: utf16::head(&item.username, 500).to_owned(),
        has_password: password.is_some(),
        has_code: item.totp.is_some(),
        has_notes: !item.notes.is_empty(),
        has_previous: !item.previous.is_empty(),
        passkeys: item.passkeys.len(),
        profile: item.profile.clone(),
        use_: item.use_,
        weak: password.is_some_and(|password| is_weak(password, &item.username, &item.sites)),
        reused: password.is_some_and(|password| uses.get(password).is_some_and(|uses| *uses > 1)),
        created_at: item.created_at,
        changed_at: item.changed_at,
        used_at: item.used_at,
    }
}

fn password_uses(data: &VaultData) -> HashMap<&str, usize> {
    let mut uses = HashMap::new();
    for password in data
        .items
        .iter()
        .filter_map(|item| item.password.as_deref())
    {
        *uses.entry(password).or_default() += 1;
    }
    uses
}

pub(crate) fn list_items(data: &VaultData, find: &str) -> Vec<LoginItem> {
    let wanted = trim(find).to_lowercase();
    let uses = password_uses(data);
    let has = |text: &String| text.to_lowercase().contains(&wanted);
    let is_wanted =
        |item: &&Item| has(&item.title) || has(&item.username) || item.sites.iter().any(has);
    let mut items: Vec<&Item> = data.items.iter().filter(is_wanted).collect();
    items.sort_by(|a, b| locale_compare(&a.title, &b.title));
    items.into_iter().map(|item| view(item, &uses)).collect()
}

/// A typed site may be a bare host or a whole address.
fn site_of(text: &str) -> Option<String> {
    let text = trim(text);
    if text.contains("://") {
        host_of_url(text)
    } else {
        host_of_url(&format!("https://{text}"))
    }
}

pub(crate) fn save_item(data: &mut VaultData, draft: LoginDraft) -> Result<LoginItem> {
    let mut seen = HashSet::new();
    let sites = draft.sites.iter().filter_map(|site| site_of(site));
    let sites: Vec<String> = sites.filter(|site| seen.insert(site.clone())).collect();
    // Read before anything changes, so a bad key leaves the login as it was.
    let code = draft.code.as_deref();
    let totp = code
        .filter(|code| !code.is_empty())
        .map(parse_totp)
        .transpose()?;
    let profile = draft.profile.filter(|profile| !profile.is_empty());
    if let Some(profile) = &profile {
        jar_of(data, Some(profile))?;
    }
    let at = match draft.id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => data
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(gone)?,
        None => {
            data.items.push(new_item("", Vec::new(), "", None));
            data.items.len() - 1
        }
    };
    let item = &mut data.items[at];
    item.title = if draft.title.is_empty() {
        sites.first().cloned().unwrap_or_default()
    } else {
        draft.title
    };
    item.sites = sites;
    item.username = draft.username;
    item.use_ = draft.use_;
    item.profile = profile;
    if let Some(notes) = draft.notes {
        item.notes = notes;
    }
    // An empty field of a form must not erase what is stored.
    if let Some(password) = draft.password.filter(|password| !password.is_empty()) {
        set_password(item, &password);
    }
    if totp.is_some() || code == Some("") {
        item.totp = totp;
    }
    item.changed_at = now_ms();
    Ok(view(&data.items[at], &password_uses(data)))
}

pub(crate) fn reveal_item(item: &Item, what: LoginSecretKind) -> Result<LoginSecret> {
    let plain = |value: String| LoginSecret {
        value,
        until: None,
        period: None,
    };
    match (what, &item.totp, &item.password) {
        (LoginSecretKind::Code, Some(totp), _) => totp_code(totp, now_ms()),
        (LoginSecretKind::Password, _, Some(password)) if !password.is_empty() => {
            Ok(plain(password.clone()))
        }
        (LoginSecretKind::Notes, ..) => Ok(plain(item.notes.clone())),
        (LoginSecretKind::Previous, ..) => Ok(plain(item.previous.join("\n"))),
        _ => Err(Error::invalid(format!(
            "That login has no {}.",
            what.as_str()
        ))),
    }
}

/// Forgetting a site takes it off every login; a login with no site left goes with it.
pub(crate) fn remove_sites(data: &mut VaultData, sites: &[String]) {
    data.items.retain_mut(|item| {
        let had_sites = !item.sites.is_empty();
        item.sites.retain(|site| under_any(site, sites).is_none());
        !(had_sites && item.sites.is_empty())
    });
}

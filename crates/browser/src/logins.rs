//! The saved logins, as the helper may have them: one thing at a time, for the site of a running
//! call. The helper never sees the vault.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_browser_vault::{
    ImportedPassword, SecretKind, UsableLogin, generate_password, is_under, remember_secret,
};
use fl_proto_services::browser::{LoginSecretKind, LoginUse, PasswordOptions};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::Offered;
use crate::profile::shown;
use crate::service::{BrowserService, locked};

/// A saved login that the agent is about to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedLogin {
    pub site: String,
    pub username: String,
}

/// Asks the person before a saved login is used; fails when they refuse.
pub type Approve = Arc<dyn Fn(AskedLogin) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Hosts that the person never wants to be asked about again, one per line.
const NEVER: &str = "never-save";

#[derive(Deserialize)]
pub(crate) struct ForSite {
    call: u64,
    site: String,
}

#[derive(Deserialize)]
pub(crate) struct Chosen {
    call: u64,
    login: String,
}

#[derive(Deserialize)]
pub(crate) struct Secret {
    #[serde(flatten)]
    chosen: Chosen,
    kind: LoginSecretKind,
}

#[derive(Deserialize)]
pub(crate) struct Created {
    #[serde(flatten)]
    place: ForSite,
    username: String,
}

#[derive(Deserialize)]
pub(crate) struct Sent {
    site: String,
    username: String,
    password: String,
    #[serde(default)]
    profile: Option<String>,
}

fn unknown() -> Error {
    Error::invalid("This login was not offered for the page.")
}

fn unapproved() -> Error {
    Error::invalid("This login needs the person's approval.")
}

impl BrowserService {
    /// A password or code goes into a page of the chat, so it is kept out of its results.
    pub(crate) fn used_secret(&self, session_id: &str, site: &str, value: &str, kind: SecretKind) {
        let mut secrets = locked(&self.secrets);
        let known = secrets.entry(session_id.to_owned()).or_default();
        known.insert(value.to_owned());
        drop(secrets);
        remember_secret(site, value, kind);
    }

    pub(crate) fn secrets_of(&self, session_id: &str) -> HashSet<String> {
        let secrets = locked(&self.secrets);
        secrets.get(session_id).cloned().unwrap_or_default()
    }

    /// Names of the logins that cover a site, to offer them to the person.
    pub(crate) async fn known_logins(&self, site: &str) -> Result<Value> {
        let all = self.vault.logins(String::new()).await?;
        let own = all
            .into_iter()
            .filter(|item| item.sites.iter().any(|saved| is_under(site, saved)));
        let shown = own.map(|item| {
            let mut shown = json!({
                "id": item.id, "username": item.username, "passkeys": item.passkeys,
            });
            if let Some(profile) = item.profile {
                shown["profile"] = json!(profile);
            }
            shown
        });
        Ok(shown.collect())
    }

    pub(crate) async fn offer_logins(&self, asked: ForSite) -> Result<Value> {
        let call = self.calls.named(Some(asked.call))?;
        let profile = Some(call.profile.clone());
        let logins = self.vault.use_logins(asked.site.clone(), profile).await?;
        let profiles = self.vault.profiles().await?;
        let names: serde_json::Map<String, Value> = profiles
            .into_iter()
            .map(|profile| (profile.id, json!(shown(&profile.name))))
            .collect();
        let told: Vec<Value> = logins.iter().map(without_secrets).collect();
        *call.offered() = Offered {
            site: asked.site,
            logins,
            approved: HashSet::new(),
        };
        Ok(json!({ "logins": told, "profiles": names }))
    }

    /// Asks the person before a login of theirs is used, once in a chat.
    pub(crate) async fn approve_login(&self, chosen: Chosen) -> Result<()> {
        let call = self.calls.named(Some(chosen.call))?;
        let (site, username, use_) = {
            let offered = call.offered();
            let login = find(&offered, &chosen.login)?;
            let elsewhere = login
                .profile
                .as_ref()
                .is_some_and(|own| *own != call.profile);
            if elsewhere {
                return Err(unknown());
            }
            (offered.site.clone(), login.username.clone(), login.use_)
        };
        if use_ == LoginUse::Never {
            let text = format!("The person keeps the login for {site} to themselves.");
            return Err(Error::invalid(text));
        }
        let key = (call.session_id.clone(), chosen.login.clone());
        if use_ == LoginUse::Ask && !locked(&self.approved).contains(&key) {
            let Some(approve) = &call.approve else {
                return Err(unapproved());
            };
            approve(AskedLogin { site, username }).await?;
            locked(&self.approved).insert(key);
        }
        call.offered().approved.insert(chosen.login);
        Ok(())
    }

    /// Hands out what goes into the page, and from then on keeps it from every model.
    pub(crate) async fn login_secret(&self, secret: Secret) -> Result<Option<String>> {
        let Secret { chosen, kind } = secret;
        let call = self.calls.named(Some(chosen.call))?;
        let (site, password) = {
            let offered = call.offered();
            let login = find(&offered, &chosen.login)?;
            if !offered.approved.contains(&chosen.login) {
                return Err(unapproved());
            }
            (offered.site.clone(), login.password.clone())
        };
        let (value, kind) = match kind {
            LoginSecretKind::Password => (password, SecretKind::Password),
            LoginSecretKind::Code => {
                let code = self.vault.code(chosen.login).await?;
                (code.map(|code| code.value), SecretKind::Code)
            }
            _ => {
                return Err(Error::invalid(
                    "Only a password or a code goes into a page.",
                ));
            }
        };
        if let Some(value) = &value {
            self.used_secret(&call.session_id, &site, value, kind);
        }
        Ok(value)
    }

    /// A strong password for a new account.
    pub(crate) fn new_password(&self, created: &Created) -> Result<String> {
        let call = self.calls.named(Some(created.place.call))?;
        let password = generate_password(PasswordOptions {
            length: 20,
            digits: true,
            symbols: true,
            words: false,
        });
        let site = &created.place.site;
        self.used_secret(&call.session_id, site, &password, SecretKind::Password);
        self.privacy.used_login(site, &created.username);
        Ok(password)
    }

    pub(crate) async fn save_login(&self, sent: Sent) -> Result<()> {
        let password = ImportedPassword {
            site: sent.site,
            username: sent.username,
            password: sent.password,
            ..ImportedPassword::default()
        };
        self.vault
            .add(Vec::new(), vec![password], sent.profile)
            .await
    }

    /// Whether what the person sent is new to the vault, and the site to save it for.
    pub(crate) async fn offer_save(&self, sent: Sent) -> Result<Value> {
        let skipped = fs::read_to_string(self.folder.join(NEVER)).unwrap_or_default();
        if skipped.split('\n').any(|host| host == sent.site) {
            return Ok(Value::Null);
        }
        let all = self.vault.logins(String::new()).await?;
        let username = sent.username.to_lowercase();
        let covers = |site: &&String| is_under(&sent.site, site);
        let found = all.into_iter().find(|item| {
            item.has_password
                && item.username.to_lowercase() == username
                && item.sites.iter().any(|site| covers(&site))
        });
        let Some(found) = found else {
            return Ok(json!({ "site": sent.site, "update": false }));
        };
        let saved = self
            .vault
            .reveal(found.id, LoginSecretKind::Password)
            .await?;
        if saved.value == sent.password {
            return Ok(Value::Null);
        }
        let site = found.sites.iter().find(covers);
        Ok(json!({ "site": site.unwrap_or(&sent.site), "update": true }))
    }

    pub(crate) fn never_offer(&self, site: &str) -> Result<()> {
        let path = self.folder.join(NEVER);
        let failed = |error| Error::file("write", &path, error);
        fs::create_dir_all(&self.folder).map_err(failed)?;
        let mut options = fs::OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path).map_err(failed)?;
        file.write_all(format!("{site}\n").as_bytes())
            .map_err(failed)
    }

    /// The person or the agent signed in on a page.
    pub(crate) fn login_sent(&self, session_id: &str, sent: &Sent) {
        if !sent.username.is_empty() {
            self.privacy.used_login(&sent.site, &sent.username);
        }
        if !sent.password.is_empty() {
            let kind = SecretKind::Password;
            self.used_secret(session_id, &sent.site, &sent.password, kind);
        }
    }
}

fn find<'a>(offered: &'a Offered, id: &str) -> Result<&'a UsableLogin> {
    let found = offered.logins.iter().find(|login| login.id == id);
    found.ok_or_else(unknown)
}

fn without_secrets(login: &UsableLogin) -> Value {
    let passkeys: Vec<&str> = login
        .passkeys
        .iter()
        .map(|key| key.rp_id.as_str())
        .collect();
    let mut told = json!({
        "id": login.id,
        "title": login.title,
        "site": login.site,
        "username": login.username,
        "use": login.use_,
        "hasPassword": login.password.is_some(),
        "hasCode": login.has_code,
        "passkeys": passkeys,
    });
    if let Some(profile) = &login.profile {
        told["profile"] = json!(profile);
    }
    told
}

/// The parameters of a message of the helper.
pub(crate) fn params<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    // The text of the error would name the value, which may be a secret.
    serde_json::from_value(value).map_err(|_| Error::invalid("A message of the helper is broken."))
}

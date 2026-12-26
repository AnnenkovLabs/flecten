//! Keeps the person's own data out of what a model reads: placeholders go to the model, the values
//! come back in what it writes.

mod hide;
mod placeholders;
mod secrets;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::redact::hide_used_secrets;
use fl_base::{BoxFuture, Error, Result};
use fl_proto_services::browser::{BrowserPrivacy, Contact};
use serde_json::Value;

use crate::sites::is_under;
use crate::store::VAULT_LOCKED;
use hide::Wanted;

pub use placeholders::{NamedLogin, Placeholder, PlaceholderKind, placeholders};
pub(crate) use secrets::encodings;
pub use secrets::{SecretKind, remember_secret};

/// Shorter values would blank ordinary words.
const SHORTEST: usize = 4;

/// What the placeholders are made from.
#[derive(Clone, Default)]
pub struct Known {
    pub privacy: BrowserPrivacy,
    pub contacts: Vec<Contact>,
    pub logins: Vec<NamedLogin>,
}

/// Where the person's data is read from: the vault.
pub trait PrivateSource: Send + Sync {
    fn known(&self) -> BoxFuture<'static, Result<Known>>;
}

pub struct PrivateData {
    source: Arc<dyn PrivateSource>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Kept for when the vault locks in the middle of a chat.
    last: Known,
    used: Vec<NamedLogin>,
}

impl PrivateData {
    pub fn new(source: Arc<dyn PrivateSource>) -> Self {
        Self {
            source,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A username that is not saved yet also gets a placeholder.
    pub fn used_login(&self, site: &str, username: &str) {
        let used = &mut self.state().used;
        if used
            .iter()
            .any(|login| login.sites[0] == site && login.username == username)
        {
            return;
        }
        used.push(NamedLogin {
            // Sorted last and in the order of use, so no login changes its name.
            id: format!("{:08}", used.len()),
            created_at: i64::MAX,
            sites: vec![site.to_owned()],
            username: username.to_owned(),
        });
    }

    async fn known(&self) -> Result<(BrowserPrivacy, Vec<Placeholder>)> {
        let found = self.source.known().await;
        let mut state = self.state();
        match found {
            Ok(known) => state.last = known,
            Err(error) if error.code == VAULT_LOCKED => {}
            Err(error) => return Err(error),
        }
        let logins = [&state.last.logins[..], &state.used].concat();
        Ok((
            state.last.privacy,
            placeholders(&logins, &state.last.contacts),
        ))
    }

    /// What the browser gives back, as the model may read it. `host` is the site of its page.
    pub fn hide<'a>(
        &'a self,
        mut value: Value,
        host: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async move {
            let (privacy, entries) = self.known().await?;
            let wanted = Wanted::new(&privacy, &entries, host);
            change_texts(&mut value, &mut |text| {
                *text = wanted.hide(&hide_used_secrets(text));
                Ok(())
            })?;
            Ok(value)
        })
    }

    /// Arguments of a tool with the person's values back in. The placeholder of a password is
    /// refused: only the engine types it, on the site it belongs to.
    pub fn fill<'a>(
        &'a self,
        mut value: Value,
        host: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async move {
            let (_, entries) = self.known().await?;
            let by_token = entries
                .iter()
                .map(|entry| (entry.token.as_str(), entry.value.as_str()));
            let by_token: HashMap<&str, &str> = by_token.collect();
            change_texts(&mut value, &mut |text| {
                *text = fill_text(text, &by_token, host)?;
                Ok(())
            })?;
            Ok(value)
        })
    }

    /// The placeholders of contacts that exist, for the text of `browser_open`.
    pub fn names(&self) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async move {
            let (_, entries) = self.known().await?;
            let contacts = entries
                .into_iter()
                .filter(|entry| entry.kind != PlaceholderKind::Username);
            Ok(contacts.map(|entry| entry.token).collect())
        })
    }
}

/// Changes every text inside plain data. Keys and the bytes of pictures stay as they are.
fn change_texts(
    value: &mut Value,
    change: &mut dyn FnMut(&mut String) -> Result<()>,
) -> Result<()> {
    match value {
        Value::String(text) => change(text),
        Value::Array(items) => items
            .iter_mut()
            .try_for_each(|item| change_texts(item, change)),
        Value::Object(fields) => {
            let is_picture = fields.contains_key("mediaType") || fields.contains_key("mimeType");
            let texts = fields
                .iter_mut()
                .filter(|(key, _)| !(is_picture && *key == "data"));
            texts
                .map(|(_, inner)| inner)
                .try_for_each(|inner| change_texts(inner, change))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
    }
}

/// Every `[[...]]` in a text: where it starts and ends.
fn tokens(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("[[").map(|at| from + at) {
        let Some(length) = text[start + 2..].find("]]") else {
            break;
        };
        found.push((start, start + 2 + length + 2));
        from = start + 2;
    }
    found
}

fn fill_text(text: &str, by_token: &HashMap<&str, &str>, host: Option<&str>) -> Result<String> {
    let mut out = String::new();
    let mut from = 0;
    for (start, end) in tokens(text) {
        let token = &text[start..end];
        let mut name = text[start + 2..end - 2].split(':');
        let (kind, site) = (
            name.next().unwrap_or_default(),
            name.next().unwrap_or_default(),
        );
        if kind == "password" || kind == "code" {
            let host = host.filter(|host| !is_under(host, site));
            let page = host
                .map(|host| format!(" This page is {host}."))
                .unwrap_or_default();
            return Err(Error::invalid(format!(
                "{token} is never typed by hand: call browser_login on {site}, which fills it.{page}"
            )));
        }
        match by_token.get(token) {
            Some(value) => {
                out.push_str(text.get(from..start).unwrap_or_default());
                out.push_str(value);
                from = end;
            }
            None if kind == "username" || kind == "email" => {
                return Err(Error::invalid(format!(
                    "There is no {token}. Use a placeholder you were shown."
                )));
            }
            None => {}
        }
    }
    Ok(out + &text[from..])
}

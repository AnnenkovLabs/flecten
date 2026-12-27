//! The person's own GitHub App: its identity, its key and the repositories it was installed on.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use fl_atlas::lines::Files;
use fl_base::redact::{SecretGuard, register_secret};
use fl_base::{Abort, Error, Result, env, time};
use indexmap::IndexMap;
use serde::Deserialize;

use crate::crypto::{HOOK, KEY, app_jwt};
use crate::http::{Api, Call};
use crate::lock;
use crate::schemas::User;
use crate::store::{InstallationRecord, RepositoryRecord, Store};

#[derive(Deserialize)]
struct Installation {
    id: i64,
    account: Option<User>,
    permissions: Option<IndexMap<String, String>>,
    html_url: Option<String>,
}

#[derive(Deserialize)]
struct Info {
    permissions: Option<IndexMap<String, String>>,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    default_branch: Option<String>,
}

#[derive(Deserialize)]
struct Repositories {
    repositories: Vec<Repository>,
}

#[derive(Deserialize)]
struct AccessToken {
    token: String,
    expires_at: String,
}

struct Session {
    token: String,
    until: i64,
    _secret: SecretGuard,
}

pub(crate) struct GitHubApp {
    pub store: Store,
    pub api: Api,
    pub profile: PathBuf,
    key: Mutex<String>,
    guards: Mutex<Vec<SecretGuard>>,
    sessions: Mutex<HashMap<i64, Session>>,
    /// Stops the page of the manifest flow.
    pub listener: Mutex<Option<Abort>>,
}

impl GitHubApp {
    pub fn new(files: Files, profile: PathBuf, api: String) -> Result<Self> {
        Ok(Self {
            store: Store::read(files)?,
            api: Api::new(api)?,
            profile,
            key: Mutex::default(),
            guards: Mutex::default(),
            sessions: Mutex::default(),
            listener: Mutex::default(),
        })
    }

    pub fn slug(&self) -> Option<String> {
        self.store.data().app.as_ref().map(|app| app.slug.clone())
    }

    pub fn bot_login(&self) -> Option<String> {
        let data = self.store.data();
        data.app.as_ref().map(|app| app.bot_login.clone())
    }

    /// Where webhooks arrive: the Flecten server, when Lines runs on one.
    pub fn hook(&self) -> Option<String> {
        let url = env::text("FLECTEN_SERVER_URL")?;
        let url = url.strip_suffix('/').unwrap_or(&url);
        Some(format!("{url}/api/github/webhook"))
    }

    pub fn person(&self) -> Option<String> {
        let data = self.store.data();
        data.person_login.clone().or_else(|| {
            let own = data.installations.iter().find(|i| i.kind == "User")?;
            Some(own.account.clone())
        })
    }

    pub async fn init(&self) -> Result<()> {
        let names = vec![KEY.to_owned(), HOOK.to_owned()];
        let secrets = fl_config::load_secrets(&self.profile, names).await;
        *lock(&self.key) = secrets.get(KEY).cloned().unwrap_or_default();
        let guards = [KEY, HOOK]
            .iter()
            .filter_map(|name| secrets.get(*name))
            .map(|value| register_secret(value));
        *lock(&self.guards) = guards.collect();
        Ok(())
    }

    pub fn stop(&self) {
        if let Some(listener) = lock(&self.listener).take() {
            listener.cancel();
        }
        lock(&self.guards).clear();
        lock(&self.sessions).clear();
    }

    pub fn forget_key(&self) {
        lock(&self.key).clear();
    }

    fn jwt(&self) -> Result<String> {
        let id = self.store.data().app.as_ref().map(|app| app.id);
        let key = lock(&self.key).clone();
        match id {
            Some(id) if !key.is_empty() => app_jwt(id, &key, time::now_ms()),
            _ => Err(Error::invalid("GitHub is not connected.")),
        }
    }

    /// A token for one installation, kept until five minutes before it expires.
    async fn token(&self, installation: i64, signal: Option<&Abort>) -> Result<String> {
        let jwt = self.jwt()?;
        if let Some(known) = lock(&self.sessions).get(&installation)
            && known.until - 5 * 60_000 > time::now_ms()
        {
            return Ok(known.token.clone());
        }
        let path = format!("/app/installations/{installation}/access_tokens");
        let call = Call {
            body: Some(serde_json::json!({})),
            signal,
            ..Call::default()
        };
        let reply = self.api.send("POST", &path, &jwt, call).await?;
        let made: AccessToken = reply
            .json()?
            .ok_or_else(|| Error::invalid("GitHub gave no token."))?;
        let session = Session {
            token: made.token.clone(),
            until: time::parse_iso(&made.expires_at).unwrap_or(0),
            _secret: register_secret(&made.token),
        };
        lock(&self.sessions).insert(installation, session);
        Ok(made.token)
    }

    /// The token of the installation that can see `repo`.
    pub async fn repo_token(&self, repo: &str, signal: Option<&Abort>) -> Result<String> {
        let found = self
            .store
            .data()
            .installations
            .iter()
            .find(|i| i.repositories.iter().any(|r| r.full_name == repo))
            .map(|i| i.id);
        let id = found
            .ok_or_else(|| Error::invalid(format!("The GitHub App is not installed on {repo}.")))?;
        self.token(id, signal).await
    }

    pub async fn refresh(&self) -> Result<()> {
        if self.store.data().app.is_none() {
            return Ok(());
        }
        let jwt = self.jwt()?;
        let mut list: Vec<Installation> = Vec::new();
        for page in 1.. {
            let path = format!("/app/installations?per_page=100&page={page}");
            let reply = self.api.send("GET", &path, &jwt, Call::default()).await?;
            let batch: Vec<Installation> = reply.json()?.unwrap_or_default();
            let size = batch.len();
            list.extend(batch);
            if size < 100 {
                break;
            }
        }
        let reply = self.api.send("GET", "/app", &jwt, Call::default()).await?;
        if let Some(Info {
            permissions: Some(permissions),
        }) = reply.json()?
            && let Some(app) = &mut self.store.data().app
        {
            app.permissions = Some(permissions);
        }
        let mut installations = Vec::new();
        for item in list {
            let before = self
                .store
                .data()
                .installations
                .iter()
                .find(|i| i.id == item.id)
                .and_then(|i| i.permissions.clone());
            // A token keeps the permissions it was made with.
            if before != item.permissions {
                lock(&self.sessions).remove(&item.id);
            }
            let token = self.token(item.id, None).await?;
            let repositories = self.repositories(&token).await?;
            let (account, kind) = match item.account {
                Some(user) => (user.login, user.kind.unwrap_or_default()),
                None => Default::default(),
            };
            installations.push(InstallationRecord {
                id: item.id,
                account,
                kind,
                permissions: item.permissions,
                url: item.html_url,
                repositories,
            });
        }
        {
            let mut data = self.store.data();
            data.installations = installations;
            data.refreshed_at = time::now_ms();
        }
        self.store.save().await
    }

    async fn repositories(&self, token: &str) -> Result<Vec<RepositoryRecord>> {
        let mut all = Vec::new();
        for page in 1.. {
            let path = format!("/installation/repositories?per_page=100&page={page}");
            let reply = self.api.send("GET", &path, token, Call::default()).await?;
            let batch = reply
                .json::<Repositories>()?
                .map_or_else(Vec::new, |found| found.repositories);
            let size = batch.len();
            all.extend(batch.into_iter().map(|r| RepositoryRecord {
                full_name: r.full_name,
                default_branch: r.default_branch.unwrap_or_else(|| "main".to_owned()),
            }));
            if size < 100 {
                break;
            }
        }
        Ok(all)
    }
}

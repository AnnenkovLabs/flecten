//! The parts of the channel and what they share.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex, Weak};

use fl_base::{Abort, Error, Result, env, time};
use fl_lines::{Line, LinesRuntime};
use indexmap::IndexMap;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::GitHubApp;
use crate::http::{Call, Reply, transient};
use crate::lock;
use crate::owner::{Owner, owners, repo_of_project};
use crate::progress::ProgressState;

/// Where GitHub is.
#[derive(Debug, Clone)]
pub struct Bases {
    /// REST and GraphQL.
    pub api: String,
    /// Prefix of a repository's git address.
    pub git: String,
}

impl Default for Bases {
    fn default() -> Self {
        Self {
            api: env::product("GITHUB_API").unwrap_or_else(|| "https://api.github.com".to_owned()),
            git: env::product("GITHUB_GIT").unwrap_or_else(|| "https://github.com/".to_owned()),
        }
    }
}

/// Where the turn of a line began: the issue or pull request, and what the person's authority covers
/// there.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Origin {
    pub repo: String,
    pub number: i64,
    /// The event traces back to the person: their account, their label, or their pull request.
    pub person: bool,
    /// The line may answer on this issue or pull request.
    pub reply: bool,
    /// Public triage is on for this issue: labels need no approval.
    pub triage: bool,
}

pub(crate) struct Hub {
    pub home: Weak<LinesRuntime>,
    pub app: GitHubApp,
    pub git: String,
    pub progress: Mutex<ProgressState>,
    pub owners: Mutex<(i64, IndexMap<String, Owner>)>,
    /// Events that are being handled now.
    pub claimed: Mutex<HashSet<String>>,
    pub permissions: Mutex<HashMap<String, (String, i64)>>,
    /// The head of each pull request as a chat last read it, which is what its review is of.
    pub read_heads: Mutex<HashMap<String, String>>,
    /// Why the last look at GitHub failed, for the settings to show.
    pub failed: Mutex<Option<String>>,
    pub comment_writes: tokio::sync::Mutex<()>,
    pub polling: Mutex<Option<Abort>>,
    pub polled: AtomicI64,
}

/// An event taken for handling. Dropped unfinished, it may be taken again.
pub(crate) struct Claim {
    hub: Arc<Hub>,
    id: String,
}

impl Claim {
    /// Marks the event as handled, unless it failed in a way that may pass.
    pub fn settle(self, result: &Result<()>) {
        if result.as_ref().err().is_none_or(|error| !transient(error)) {
            let id = self.id.clone();
            self.hub.app.store.data().seen.insert(id, time::now_ms());
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        lock(&self.hub.claimed).remove(&self.id);
    }
}

impl Hub {
    pub fn home(&self) -> Result<Arc<LinesRuntime>> {
        self.home
            .upgrade()
            .ok_or_else(|| Error::invalid("Lines has stopped."))
    }

    pub fn changed(&self) {
        if let Ok(home) = self.home() {
            home.changed();
        }
    }

    /// At most once per id; webhook deliveries and polled events share this.
    pub fn claim(self: &Arc<Self>, id: &str) -> Option<Claim> {
        if self.app.store.data().seen.contains_key(id) || !lock(&self.claimed).insert(id.to_owned())
        {
            return None;
        }
        Some(Claim {
            hub: self.clone(),
            id: id.to_owned(),
        })
    }

    /// Repositories and the line that answers for each; read again when older than half a minute.
    pub async fn owners(&self, force: bool) -> Result<IndexMap<String, Owner>> {
        let (at, known) = lock(&self.owners).clone();
        if !force && time::now_ms() - at <= 30_000 {
            return Ok(known);
        }
        let found = owners(&*self.home()?).await?;
        *lock(&self.owners) = (time::now_ms(), found.clone());
        Ok(found)
    }

    /// The owner as last read.
    pub fn owner(&self, repo: &str) -> Option<Owner> {
        lock(&self.owners).1.get(repo).cloned()
    }

    /// `repo` when this line answers for it.
    pub async fn owned_repo(&self, line: &Line, repo: &str) -> Result<()> {
        let owners = self.owners(false).await?;
        match owners.get(repo) {
            Some(owner) if owner.line.id == line.id => Ok(()),
            _ => Err(Error::invalid(format!("You do not own {repo} on GitHub."))),
        }
    }

    pub async fn repo_of_project(&self, line: &Line, project: &str) -> Result<String> {
        let repo = repo_of_project(project)
            .await
            .ok_or_else(|| Error::invalid("This project has no GitHub remote."))?;
        self.owned_repo(line, &repo).await?;
        Ok(repo)
    }

    pub fn origin_of(&self, line: &Line) -> Option<Origin> {
        let key = lock(&line.book).current()?.dedupe_key.clone()?;
        self.app.store.data().origins.get(&key).cloned()
    }

    /// One request with the token of the repository's installation.
    pub async fn request(
        &self,
        method: &str,
        repo: &str,
        path: &str,
        call: Call<'_>,
    ) -> Result<Reply> {
        let token = self.app.repo_token(repo, call.signal).await?;
        self.app.api.send(method, path, &token, call).await
    }

    /// A parsed `GET`.
    pub async fn get<T: DeserializeOwned>(&self, repo: &str, path: &str) -> Result<Option<T>> {
        self.request("GET", repo, path, Call::default())
            .await?
            .json()
    }

    /// A list, empty when GitHub sends none.
    pub async fn list<T: DeserializeOwned>(&self, repo: &str, path: &str) -> Result<Vec<T>> {
        Ok(self.get::<Vec<T>>(repo, path).await?.unwrap_or_default())
    }

    /// For what REST cannot do. GraphQL answers 200 with `errors` when it refuses.
    pub async fn graphql(&self, repo: &str, query: &str, variables: Value) -> Result<Value> {
        let call = Call {
            body: Some(json!({ "query": query, "variables": variables })),
            ..Call::default()
        };
        let reply = self.request("POST", repo, "/graphql", call).await?;
        let mut answer: Value = reply.json()?.unwrap_or_default();
        let errors: Vec<_> = answer["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|error| error["message"].as_str())
            .collect();
        if !errors.is_empty() {
            return Err(Error::invalid(errors.join(" ")));
        }
        Ok(answer["data"].take())
    }

    pub fn saw_head(&self, chat: &str, repo: &str, number: i64, sha: &str) {
        let key = format!("{chat}/{repo}#{number}");
        lock(&self.read_heads).insert(key, sha.to_owned());
    }

    pub fn seen_head(&self, chat: &str, repo: &str, number: i64) -> Option<String> {
        let key = format!("{chat}/{repo}#{number}");
        lock(&self.read_heads).get(&key).cloned()
    }

    pub fn default_branch(&self, repo: &str) -> String {
        self.app
            .store
            .data()
            .installations
            .iter()
            .flat_map(|i| &i.repositories)
            .find(|r| r.full_name == repo)
            .map_or_else(|| "main".to_owned(), |r| r.default_branch.clone())
    }

    /// Git remote address of a repository.
    pub fn git_url(&self, repo: &str) -> String {
        format!("{}{repo}.git", self.git)
    }
}

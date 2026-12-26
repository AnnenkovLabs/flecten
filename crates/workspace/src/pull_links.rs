//! Which pull requests belong to which chat, kept in `pulls.json` of the project.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::fs::write_atomic_sync;
use fl_base::{BoxFuture, Error, Result, hash, paths};
use fl_git::github::{NewsItem, Seen};
use fl_proto_services::git::{Pull, PullLink, PullLinks, PullNews};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// A link with what watching it remembers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredLink {
    pub pull: Pull,
    pub watching: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub news: Option<PullNews>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Seen>,
    /// News the chat has not been told yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Vec<NewsItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<bool>,
}

impl StoredLink {
    pub(crate) fn has_pending(&self) -> bool {
        self.pending.as_ref().is_some_and(|items| !items.is_empty())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Chat {
    links: Vec<StoredLink>,
    /// Pull requests the person unlinked: not found again by themselves.
    removed: Vec<String>,
}

type Stored = IndexMap<String, Chat>;

/// A change of one stored link.
pub type LinkEdit = Box<dyn FnOnce(&mut StoredLink) + Send>;

pub fn pull_key(repo: &str, number: u64) -> String {
    format!("{}#{number}", repo.to_lowercase())
}

fn key_of(pull: &Pull) -> String {
    pull_key(&pull.repo, pull.number)
}

fn public(state: &Stored) -> PullLinks {
    state
        .iter()
        .filter(|(_, chat)| !chat.links.is_empty())
        .map(|(session, chat)| {
            let links = chat.links.iter().map(|link| PullLink {
                pull: link.pull.clone(),
                watching: link.watching,
                news: link.news.clone(),
            });
            (session.clone(), links.collect())
        })
        .collect()
}

/// Only a file that cannot be read as links is set aside; a failing disk keeps it in place.
fn load(path: &Path) -> Result<Stored> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Stored::new()),
        Err(error) => return Err(Error::file("read", path, error)),
    };
    if let Ok(stored) = fl_base::json::from_slice(&bytes) {
        return Ok(stored);
    }
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".invalid-{}", hash::uuid()));
    match std::fs::rename(path, &aside) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Error::file("move", path, error)),
        _ => Ok(Stored::new()),
    }
}

type Changed = Arc<dyn Fn(PullLinks) + Send + Sync>;

struct Inner {
    path: PathBuf,
    /// Held while reading and writing, so changes happen one after another.
    state: Mutex<Option<Stored>>,
    changed: Changed,
}

impl Inner {
    async fn read<'a>(&self, state: &'a mut Option<Stored>) -> Result<&'a Stored> {
        if state.is_none() {
            let path = self.path.clone();
            *state = Some(crate::on_disk(move || load(&path)).await?);
        }
        Ok(state.get_or_insert_default())
    }
}

/// The links of one project. Cloning shares them.
#[derive(Clone)]
pub struct PullLinkStore(Arc<Inner>);

impl PullLinkStore {
    /// `changed` hears the links whenever what the window shows of them changed.
    pub fn new(project: &Path, changed: Arc<dyn Fn(PullLinks) + Send + Sync>) -> Self {
        Self(Arc::new(Inner {
            path: paths::project_paths(project).flecten.join("pulls.json"),
            state: Mutex::new(None),
            changed,
        }))
    }

    fn change(
        &self,
        edit: Box<dyn FnOnce(&mut Stored) + Send>,
    ) -> BoxFuture<'static, Result<PullLinks>> {
        let inner = self.0.clone();
        let work = async move {
            let mut state = inner.state.lock().await;
            let before = inner.read(&mut state).await?;
            let mut current = before.clone();
            edit(&mut current);
            let links = public(&current);
            if current != *before {
                let mut text = serde_json::to_vec(&current)
                    .map_err(|error| Error::internal(error.to_string()))?;
                text.push(b'\n');
                let shown = public(before) != links;
                let path = inner.path.clone();
                crate::on_disk(move || write_atomic_sync(&path, &text, None)).await?;
                *state = Some(current);
                if shown {
                    (inner.changed)(links.clone());
                }
            }
            Ok(links)
        };
        fl_base::task::detached("write of pull links", Box::pin(work))
    }

    /// Links a pull request. One `discovered` by the runtime stays away once it was unlinked.
    pub fn link(
        &self,
        session_id: &str,
        pull: Pull,
        discovered: bool,
    ) -> BoxFuture<'static, Result<PullLinks>> {
        let session = session_id.to_owned();
        self.change(Box::new(move |state| {
            let chat = state.entry(session).or_default();
            let key = key_of(&pull);
            if discovered && chat.removed.contains(&key) {
                return;
            }
            chat.removed.retain(|removed| *removed != key);
            match chat.links.iter_mut().find(|link| key_of(&link.pull) == key) {
                Some(link) => {
                    if link.pull.updated_at <= pull.updated_at {
                        link.pull = pull;
                    }
                }
                None => chat.links.push(StoredLink {
                    pull,
                    watching: false,
                    news: None,
                    seen: None,
                    pending: None,
                    rounds: None,
                    wake_head: None,
                    generation: None,
                    head_at: None,
                    unavailable: None,
                }),
            }
        }))
    }

    pub fn unlink(&self, session_id: &str, key: &str) -> BoxFuture<'static, Result<PullLinks>> {
        let (session, key) = (session_id.to_owned(), key.to_owned());
        self.change(Box::new(move |state| {
            let Some(chat) = state.get_mut(&session) else {
                return;
            };
            chat.links.retain(|link| key_of(&link.pull) != key);
            if !chat.removed.contains(&key) {
                chat.removed.push(key);
            }
        }))
    }

    pub fn list(&self) -> BoxFuture<'static, Result<PullLinks>> {
        self.change(Box::new(|_| {}))
    }

    /// Every link as `(session, key, link)`.
    pub fn entries(&self) -> BoxFuture<'static, Result<Vec<(String, String, StoredLink)>>> {
        let inner = self.0.clone();
        Box::pin(async move {
            let mut state = inner.state.lock().await;
            let state = inner.read(&mut state).await?;
            Ok(state
                .iter()
                .flat_map(|(session, chat)| {
                    chat.links
                        .iter()
                        .map(|link| (session.clone(), key_of(&link.pull), link.clone()))
                })
                .collect())
        })
    }

    pub fn update(
        &self,
        session_id: &str,
        key: &str,
        edit: LinkEdit,
    ) -> BoxFuture<'static, Result<PullLinks>> {
        let (session, key) = (session_id.to_owned(), key.to_owned());
        self.change(Box::new(move |state| {
            let links = state.get_mut(&session).into_iter();
            for link in links.flat_map(|chat| &mut chat.links) {
                if key_of(&link.pull) == key {
                    edit(link);
                    break;
                }
            }
        }))
    }

    pub fn forget(&self, session_id: &str) -> BoxFuture<'static, Result<PullLinks>> {
        let session = session_id.to_owned();
        self.change(Box::new(move |state| {
            state.shift_remove(&session);
        }))
    }

    /// Waits for the writes under way.
    pub fn settled(&self) -> BoxFuture<'static, ()> {
        let inner = self.0.clone();
        Box::pin(async move {
            drop(inner.state.lock().await);
        })
    }
}

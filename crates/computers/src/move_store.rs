//! The journals of moves: what windows see, plus what it takes to go on with them.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::time::{now_ms, parse_iso};
use fl_base::{Abort, BoxFuture, Result, fs};
use fl_proto::Validate;
use fl_proto_services::moves::{Move, MoveEnd, MoveManifest, move_id};
use serde::{Deserialize, Serialize};

use crate::store::Log;
use crate::util::turn;

pub(crate) const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum End {
    From,
    To,
}

/// Whether the folder of an end is the scratch folder of its computer.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct Scratch {
    pub(crate) from: bool,
    pub(crate) to: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Journal {
    #[serde(flatten)]
    pub(crate) mv: Move,
    pub(crate) include: Vec<String>,
    pub(crate) projectless: Scratch,
    /// The target folder was made for this move.
    pub(crate) new_folder: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) manifest: Option<MoveManifest>,
    /// The person asked for the chat back.
    pub(crate) taking: bool,
    /// The chat was given back while the target was away: it still has to hear that.
    pub(crate) owes: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) finished_at: Option<String>,
}

impl Journal {
    pub(crate) fn end(&self, end: End) -> &MoveEnd {
        match end {
            End::From => &self.mv.from,
            End::To => &self.mv.to,
        }
    }

    pub(crate) fn scratch(&self, end: End) -> bool {
        match end {
            End::From => self.projectless.from,
            End::To => self.projectless.to,
        }
    }

    /// Whether it finished more than a day ago.
    pub(crate) fn old(&self) -> bool {
        self.finished_at
            .as_deref()
            .and_then(parse_iso)
            .is_some_and(|at| now_ms() - at >= DAY.as_millis() as i64)
    }

    fn checked(mut self) -> Result<Self> {
        self.mv.validate("")?;
        self.manifest.validate("manifest")?;
        Ok(self)
    }
}

pub(crate) struct MoveStore {
    profile: PathBuf,
    folder: PathBuf,
    writing: fl_base::Serializer,
    log: Log,
}

fn known_id(id: &str) -> bool {
    move_id(id, "", "id").is_ok()
}

impl MoveStore {
    pub(crate) fn new(profile: &Path, log: Log) -> Self {
        Self {
            profile: profile.to_owned(),
            folder: profile.join("computers").join("moves"),
            writing: fl_base::Serializer::new(),
            log,
        }
    }

    /// Saves one after the other: an older state must never replace a newer one.
    pub(crate) fn save(&self, journal: &Journal) -> BoxFuture<'static, Result<()>> {
        let checked = journal.clone().checked().and_then(|journal| {
            let line = format!("{}\n", serde_json::to_string(&journal)?);
            Ok((self.folder.join(format!("{}.json", journal.mv.id)), line))
        });
        let waiting = turn(&self.writing);
        Box::pin(async move {
            let _turn = waiting.await?;
            let (path, line) = checked?;
            fs::write_atomic(&path, line.into_bytes(), Some(0o600), &Abort::new()).await
        })
    }

    async fn read(&self, path: &Path) -> Result<Journal> {
        let text = tokio::fs::read_to_string(path).await?;
        fl_base::json::from_str::<Journal>(&text)?.checked()
    }

    /// Reads what is left, forgets what finished a day ago and packages nobody remembers.
    pub(crate) async fn load(&self) -> Vec<Journal> {
        let mut journals = Vec::new();
        let mut known = HashSet::new();
        for name in names(&self.folder).await {
            let Some(id) = name.strip_suffix(".json").filter(|id| known_id(id)) else {
                continue;
            };
            known.insert(id.to_owned());
            let path = self.folder.join(&name);
            match self.read(&path).await {
                Ok(journal) if !journal.owes && journal.old() => {
                    let _ = tokio::fs::remove_file(&path).await;
                }
                Ok(journal) => journals.push(journal),
                Err(error) => (self.log)(&format!(
                    "computers: move {id}: {}",
                    redact(&error.to_string())
                )),
            }
        }
        self.sweep(&known).await;
        journals
    }

    /// `<profile>/moves` holds the packages of both sides; only the side that leads a move has a
    /// journal.
    async fn sweep(&self, known: &HashSet<String>) {
        let folder = self.profile.join("moves");
        for name in names(&folder).await {
            let id = name.split('.').next().unwrap_or_default();
            if !known_id(id) || known.contains(id) {
                continue;
            }
            let path = folder.join(&name);
            let Ok(found) = tokio::fs::metadata(&path).await else {
                continue;
            };
            let age = found.modified().ok().and_then(|at| at.elapsed().ok());
            if age.is_none_or(|age| age <= DAY) {
                continue;
            }
            let _ = if found.is_dir() {
                tokio::fs::remove_dir_all(&path).await
            } else {
                tokio::fs::remove_file(&path).await
            };
        }
    }
}

async fn names(folder: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else {
        return names;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        names.extend(entry.file_name().into_string().ok());
    }
    names
}

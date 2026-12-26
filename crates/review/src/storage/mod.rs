//! Review runs, decisions and suggestions on disk, in the `reviews` folder of the state folder.

mod notes;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use fl_base::{Abort, Error, Result, Serializer};
use fl_proto_services::review::{ReviewTarget, is_review_run_id};
use fl_proto_services::review_findings::{FindingStanding, finding_standing};
use fl_proto_services::review_run::{ReviewRun, ReviewRunRef, ReviewRunStatus};
use serde::Serialize;

pub(crate) use notes::Dismissal;

const KEPT_RUNS: usize = 60;

pub(crate) struct Storage {
    dir: PathBuf,
    /// Writes of runs never overlap, so a later save cannot be overtaken by an earlier one.
    writes: Serializer,
}

async fn read_json(path: &Path) -> Option<serde_json::Value> {
    let bytes = tokio::fs::read(path).await.ok()?;
    fl_base::json::parse(&fl_base::strings::lossy(bytes)).ok()
}

async fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let value = serde_json::to_value(value).map_err(|e| Error::internal(e.to_string()))?;
    let text = format!("{}\n", fl_base::json::stringify_pretty(&value));
    fl_base::fs::write_atomic(path, text.into_bytes(), None, &Abort::new()).await
}

pub(crate) fn to_run_ref(run: &ReviewRun) -> ReviewRunRef {
    let standing = run
        .findings
        .iter()
        .filter(|finding| {
            matches!(
                finding_standing(finding, run.mode),
                FindingStanding::Finding | FindingStanding::Question
            )
        })
        .count();
    ReviewRunRef {
        id: run.id.clone(),
        created_at: run.created_at.clone(),
        status: run.status,
        mode: run.mode,
        target: run.target.clone(),
        round: run.round,
        findings: standing as u64,
        score: run.score,
        verdict: run.verdict,
        incomplete: run.incomplete,
    }
}

impl Storage {
    pub fn new(project: &Path) -> Self {
        let dir = fl_base::paths::resolve_state_root(project).join("reviews");
        Self {
            dir,
            writes: Serializer::new(),
        }
    }

    fn run_path(&self, id: &str) -> Result<PathBuf> {
        if !is_review_run_id(id) {
            return Err(Error::invalid("Invalid review run id."));
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    /// Writes the run as it stands when its turn comes.
    pub async fn save(&self, run: &Mutex<ReviewRun>) -> Result<()> {
        let _turn = self.writes.turn(&Abort::new()).await?;
        let snapshot = crate::runner::lock(run).clone();
        write_json(&self.run_path(&snapshot.id)?, &snapshot).await
    }

    pub async fn load(&self, id: &str) -> Option<ReviewRun> {
        let value = read_json(&self.run_path(id).ok()?).await?;
        ReviewRun::parse(value).ok()
    }

    /// Newest first.
    pub async fn list(&self) -> Vec<ReviewRunRef> {
        let mut refs = Vec::new();
        let Ok(mut entries) = tokio::fs::read_dir(&self.dir).await else {
            return refs;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json")) else {
                continue;
            };
            if let Some(run) = self.load(id).await {
                refs.push(to_run_ref(&run));
            }
        }
        refs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        refs
    }

    /// A missing file is already deleted.
    pub async fn delete(&self, id: &str) -> Result<()> {
        let path = self.run_path(id)?;
        let _turn = self.writes.turn(&Abort::new()).await?;
        let _ = tokio::fs::remove_file(path).await;
        Ok(())
    }

    /// Keeps the newest runs. A run that is still going is never removed.
    pub async fn prune(&self) {
        for run in self.list().await.into_iter().skip(KEPT_RUNS) {
            if run.status != ReviewRunStatus::Running {
                let _ = self.delete(&run.id).await;
            }
        }
    }

    pub async fn next_round(&self, target: &ReviewTarget) -> u64 {
        let runs = self.list().await;
        runs.iter().filter(|run| run.target == *target).count() as u64 + 1
    }
}

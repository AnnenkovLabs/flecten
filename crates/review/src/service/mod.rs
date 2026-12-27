//! The review service of one project: one run at a time, history and decisions on disk.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::{SessionLogs, SubagentChildRunner};
use fl_proto_services::review::{
    ReviewModel, ReviewReply, ReviewStartInput, ReviewTriage, ReviewTriageInput,
};
use fl_proto_services::review_findings::score_findings;
use fl_proto_services::review_run::{
    ReviewDismissal, ReviewNoteCode, ReviewRun, ReviewRunStatus, ReviewStage, ReviewSuggestions,
};
use tokio::sync::watch;

use crate::agents::system::fix_handoff;
use crate::overview::build_overview;
use crate::runner::{SharedRun, execute_review_run, lock, note, stop_open_jobs};
use crate::sessions::SessionFactsReader;
use crate::storage::{Dismissal, Storage, to_run_ref};

mod new_run;
mod suggest;

use new_run::{new_run, unique_models};

/// The part of the settings a review reads.
#[derive(Debug, Clone)]
pub struct ReviewConfig {
    pub provider: String,
    pub model: String,
    pub max_concurrent: u64,
}

impl From<&fl_config::HarnessConfig> for ReviewConfig {
    fn from(config: &fl_config::HarnessConfig) -> Self {
        Self {
            provider: config.provider.clone(),
            model: config.model.clone(),
            max_concurrent: config.sessions.max_concurrent,
        }
    }
}

/// What the app gives a review.
pub struct ReviewDeps {
    pub cwd: PathBuf,
    pub config: Arc<dyn Fn() -> ReviewConfig + Send + Sync>,
    pub run_child: SubagentChildRunner,
    pub sessions: Arc<dyn SessionLogs>,
}

impl ReviewDeps {
    pub(crate) fn default_model(&self) -> ReviewModel {
        let config = (self.config)();
        ReviewModel {
            provider: config.provider,
            model: config.model,
        }
    }
}

struct Active {
    id: String,
    run: SharedRun,
    abort: Abort,
    done: watch::Receiver<bool>,
}

#[derive(Default)]
pub(crate) struct State {
    active: Option<Active>,
    /// Finished runs that did not reach the disk: their copy there is stale.
    unsaved: Vec<SharedRun>,
    starting: bool,
    pub(super) suggestions: Option<ReviewSuggestions>,
    pub(super) suggestions_read: bool,
    pub(super) suggesting: Option<Abort>,
}

pub(crate) struct Inner {
    pub(super) deps: ReviewDeps,
    pub(super) storage: Storage,
    pub(super) reader: SessionFactsReader,
    pub(super) state: Mutex<State>,
    /// Triage reads, changes and writes a run and the decisions: one at a time.
    triage: tokio::sync::Mutex<()>,
}

/// Answers the `review.*` commands.
#[derive(Clone)]
pub struct ReviewService(pub(super) Arc<Inner>);

struct Starting<'a>(&'a Mutex<State>);

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        lock(self.0).starting = false;
    }
}

fn run_reply(run: &SharedRun) -> ReviewReply {
    ReviewReply {
        run: Some(lock(run).clone()),
        ..ReviewReply::default()
    }
}

async fn finished(mut done: watch::Receiver<bool>) {
    // A dropped sender means the task is gone, which also ends the wait.
    let _ = done.wait_for(|done| *done).await;
}

impl ReviewService {
    pub fn new(deps: ReviewDeps) -> Self {
        let storage = Storage::new(&deps.cwd);
        let reader = SessionFactsReader::new(deps.cwd.clone(), deps.sessions.clone());
        Self(Arc::new(Inner {
            deps,
            storage,
            reader,
            state: Mutex::default(),
            triage: tokio::sync::Mutex::default(),
        }))
    }

    /// A run or suggestions are going on, so a restart would cut them off.
    pub fn busy(&self) -> bool {
        let state = lock(&self.0.state);
        state.starting || state.active.is_some() || state.suggesting.is_some()
    }

    /// The run held in memory: the one going on, or one the disk does not have.
    fn held_run(&self, id: &str) -> Option<SharedRun> {
        let state = lock(&self.0.state);
        state
            .active
            .as_ref()
            .filter(|active| active.id == id)
            .map(|active| active.run.clone())
            .or_else(|| {
                let lost = state.unsaved.iter().find(|run| lock(run).id == id);
                lost.cloned()
            })
    }

    /// A stored run that says running while nothing runs was cut off by a restart.
    async fn settle(&self, run: ReviewRun) -> SharedRun {
        let cut_off = run.status == ReviewRunStatus::Running && self.held_run(&run.id).is_none();
        let shared = Arc::new(Mutex::new(run));
        if cut_off {
            {
                let mut run = lock(&shared);
                run.status = ReviewRunStatus::Stopped;
                run.stage = ReviewStage::Done;
                run.incomplete = true;
                run.finished_at = Some(fl_base::time::now_iso());
                note(&mut run, ReviewNoteCode::Interrupted, None);
                stop_open_jobs(&mut run);
            }
            let _ = self.0.storage.save(&shared).await;
        }
        shared
    }

    async fn find(&self, id: &str) -> Result<SharedRun> {
        if let Some(run) = self.held_run(id) {
            return Ok(run);
        }
        match self.0.storage.load(id).await {
            Some(run) => Ok(self.settle(run).await),
            None => Err(Error::invalid(format!(
                "Review run \"{id}\" was not found."
            ))),
        }
    }

    async fn halt(&self, id: &str) {
        let done = {
            let state = lock(&self.0.state);
            state
                .active
                .as_ref()
                .filter(|active| active.id == id)
                .map(|active| {
                    active.abort.cancel();
                    active.done.clone()
                })
        };
        if let Some(done) = done {
            finished(done).await;
        }
    }

    async fn dismissals(&self) -> Vec<ReviewDismissal> {
        let stored = self.0.storage.dismissals().await;
        stored
            .into_iter()
            .map(|item| ReviewDismissal {
                file: item.file,
                title: item.title,
            })
            .collect()
    }

    pub async fn overview(&self) -> Result<ReviewReply> {
        let active = lock(&self.0.state)
            .active
            .as_ref()
            .map(|active| active.id.clone());
        let (overview, suggestions, dismissals) = tokio::join!(
            build_overview(&self.0.deps.cwd, &self.0.reader, active),
            self.current_suggestions(),
            self.dismissals()
        );
        let mut overview = overview?;
        overview.dismissals = dismissals;
        Ok(ReviewReply {
            overview: Some(overview),
            suggestions,
            ..ReviewReply::default()
        })
    }

    pub async fn start(&self, input: ReviewStartInput) -> Result<ReviewReply> {
        {
            let mut state = lock(&self.0.state);
            if state.active.is_some() || state.starting {
                return Err(Error::invalid(
                    "A review is already running. Stop it or wait until it finishes.",
                ));
            }
            state.starting = true;
        }
        let _starting = Starting(&self.0.state);
        let models = unique_models(input.models.as_deref(), self.0.deps.default_model());
        let run = Arc::new(Mutex::new(new_run(&input, models)));
        self.0.storage.save(&run).await?;
        let reply = run_reply(&run);
        let id = lock(&run).id.clone();
        let abort = Abort::new();
        let (finish, done) = watch::channel(false);
        lock(&self.0.state).active = Some(Active {
            id: id.clone(),
            run: run.clone(),
            abort: abort.clone(),
            done,
        });
        let service = self.clone();
        let work = async move {
            let inner = &service.0;
            let saved =
                execute_review_run(&inner.deps, &inner.storage, &inner.reader, &run, &abort).await;
            {
                let mut state = lock(&inner.state);
                if !saved {
                    state.unsaved.push(run.clone());
                }
                if state.active.as_ref().is_some_and(|active| active.id == id) {
                    state.active = None;
                }
            }
            let _ = finish.send(true);
            inner.storage.prune().await;
        };
        fl_base::task::spawn("review run", Box::pin(work));
        Ok(reply)
    }

    pub async fn get(&self, id: &str) -> Result<ReviewReply> {
        Ok(run_reply(&self.find(id).await?))
    }

    pub async fn stop(&self, id: &str) -> Result<ReviewReply> {
        self.halt(id).await;
        self.get(id).await
    }

    pub async fn list(&self) -> Result<ReviewReply> {
        let mut runs = self.0.storage.list().await;
        for entry in &mut runs {
            if let Some(held) = self.held_run(&entry.id) {
                *entry = to_run_ref(&lock(&held));
            } else if entry.status == ReviewRunStatus::Running
                && let Some(stored) = self.0.storage.load(&entry.id).await
            {
                let settled = self.settle(stored).await;
                *entry = to_run_ref(&lock(&settled));
            }
        }
        Ok(ReviewReply {
            runs: Some(runs),
            ..ReviewReply::default()
        })
    }

    pub async fn triage(&self, input: ReviewTriageInput) -> Result<ReviewReply> {
        let _turn = self.0.triage.lock().await;
        let shared = self.find(&input.id).await?;
        let decision = |finding: &fl_proto_services::review_run::ReviewFinding| Dismissal {
            file: finding.file.clone(),
            title: finding.title.clone(),
            created_at: String::new(),
            evidence: finding.evidence.clone(),
        };
        let (mut remembered, mut reopened, mut handoff) = (Vec::new(), Vec::new(), None);
        {
            let mut run = lock(&shared);
            let wanted = |id: &String| input.finding_ids.contains(id);
            for finding in run
                .findings
                .iter_mut()
                .filter(|finding| wanted(&finding.id))
            {
                if finding.triage == ReviewTriage::Intended
                    && input.triage != ReviewTriage::Intended
                {
                    reopened.push(decision(finding));
                }
                finding.triage = input.triage;
                if input.triage == ReviewTriage::Intended {
                    remembered.push(decision(finding));
                }
            }
            // A dismissed finding no longer counts, so the numbers follow the triage.
            if run.status != ReviewRunStatus::Running {
                let (score, verdict) = score_findings(&run.findings, run.mode);
                run.score = Some(f64::from(score));
                run.verdict = Some(verdict);
            }
            let selected: Vec<_> = run
                .findings
                .iter()
                .filter(|finding| wanted(&finding.id))
                .collect();
            if input.triage == ReviewTriage::Fixing && !selected.is_empty() {
                handoff = Some(fix_handoff(&selected));
            }
        }
        self.0.storage.remember(&remembered).await?;
        self.0.storage.forget(&reopened).await?;
        self.0.storage.save(&shared).await?;
        Ok(ReviewReply {
            handoff,
            ..run_reply(&shared)
        })
    }

    /// Takes back an "intended" decision whose run may be long gone.
    pub async fn forget(&self, entry: ReviewDismissal) -> Result<ReviewReply> {
        let _turn = self.0.triage.lock().await;
        let stored = self.0.storage.dismissals().await;
        let entries: Vec<Dismissal> = stored
            .into_iter()
            .filter(|item| item.file == entry.file && item.title == entry.title)
            .collect();
        self.0.storage.forget(&entries).await?;
        self.overview().await
    }

    pub async fn delete(&self, id: &str) -> Result<ReviewReply> {
        self.halt(id).await;
        lock(&self.0.state).unsaved.retain(|run| lock(run).id != id);
        self.0.storage.delete(id).await?;
        Ok(ReviewReply {
            runs: Some(self.0.storage.list().await),
            ..ReviewReply::default()
        })
    }

    /// Stops the run and the suggestions and waits for the run to be saved.
    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        let done = {
            let mut state = lock(&self.0.state);
            if let Some(abort) = state.suggesting.take() {
                abort.cancel();
            }
            state.active.as_ref().map(|active| {
                active.abort.cancel();
                active.done.clone()
            })
        };
        Box::pin(async move {
            if let Some(done) = done {
                finished(done).await;
            }
        })
    }
}

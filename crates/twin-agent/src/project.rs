//! Twin of one project, for the window and for the chats.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::redact::Redactor;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::{Twin, TwinLesson};
use fl_proto::Validate;
use fl_proto::model_choice::ModelChoice;
use fl_proto_services::twin::{TwinDecision, TwinDelegateInput, TwinEpisode, TwinSnapshot};
use fl_session::SessionParts;
use serde_json::Value;

use crate::episode::episode_message;
use crate::import::absorb;
use crate::learn::{Learned, Lesson};
use crate::state::Project;
use crate::target::TwinTarget;
use crate::tools::TwinToolSet;
use crate::trace::Trace;
use crate::watch::TwinAccess;

/// Makes the target for a chosen model, or for that of the settings.
pub type PickTarget = Arc<dyn Fn(Option<&ModelChoice>) -> Result<TwinTarget> + Send + Sync>;

/// Fails for a model the settings do not have.
pub type CheckChoice = Arc<dyn Fn(&ModelChoice) -> Result<()> + Send + Sync>;

/// What Twin needs of the program around it. Every function reads the settings in force now.
pub struct TwinOptions {
    pub cwd: PathBuf,
    /// Another profile than that of the user, for tests.
    pub home: Option<PathBuf>,
    pub secrets: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
    pub target: PickTarget,
    /// Who answers when the model of Twin fails.
    pub fallback: Arc<dyn Fn() -> Option<TwinTarget> + Send + Sync>,
    pub validate_choice: CheckChoice,
    pub access: Arc<dyn Fn() -> TwinAccess + Send + Sync>,
    pub tools: TwinToolSet,
    /// What the sessions of its agents are built from.
    pub parts: SessionParts,
}

/// The learned taste and voice of the user in one project. It is never project memory. Cloning is
/// cheap; `dispose` ends it.
#[derive(Clone)]
pub struct ProjectTwin(Arc<Project>);

type Snapshot = BoxFuture<'static, Result<TwinSnapshot>>;

impl ProjectTwin {
    /// Reads the state of the project. A broken one shows as an error in every snapshot.
    pub fn open(options: TwinOptions) -> BoxFuture<'static, Self> {
        Box::pin(async move { Self(Project::open(options).await) })
    }

    /// Settings, cases and the import in progress.
    pub fn get(&self) -> Snapshot {
        Box::pin(self.0.clone().get())
    }

    /// Looks for histories to learn from.
    pub fn scan(&self) -> Snapshot {
        Box::pin(self.0.clone().scan())
    }

    /// Starts an import (`TwinTrain`) and returns at once.
    pub fn train(&self, input: Value) -> Snapshot {
        Box::pin(self.0.clone().train(input))
    }

    /// Stops the import and waits for its end.
    pub fn cancel(&self) -> Snapshot {
        let project = self.0.clone();
        Box::pin(async move {
            project.stop_import("Learning cancelled by the user.").await;
            project.get().await
        })
    }

    /// Changes one trait (`TwinUpdate`).
    pub fn update(&self, input: Value) -> Snapshot {
        Box::pin(self.0.clone().update(input))
    }

    /// Changes the settings (`TwinConfigure`). Switching off stops the import.
    pub fn configure(&self, input: Value) -> Snapshot {
        Box::pin(self.0.clone().configure(input))
    }

    /// Takes or drops a waiting candidate (`TwinReview`).
    pub fn review(&self, input: Value) -> Snapshot {
        Box::pin(self.0.clone().review(input))
    }

    /// Removes a trait (`TwinForget`).
    pub fn forget(&self, input: Value) -> Snapshot {
        Box::pin(self.0.clone().forget(input))
    }

    /// Adds a trait in the words of the user (`TwinTeach`).
    pub fn teach(&self, input: Value) -> Snapshot {
        Box::pin(self.0.clone().teach(input))
    }

    /// Stops the import and every agent, and waits for them.
    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        let project = self.0.clone();
        Box::pin(async move {
            project.lifetime.abort(Error::cancelled());
            project.imports.settled().await;
            project.watch.agents().dispose().await;
        })
    }
}

impl Twin for ProjectTwin {
    fn snapshot(&self) -> Snapshot {
        self.get()
    }

    fn delegate(
        &self,
        input: TwinDelegateInput,
        signal: Abort,
    ) -> BoxFuture<'static, Result<TwinDecision>> {
        let project = self.0.clone();
        Box::pin(async move {
            let input = without_secrets(input, &project.secrets())?;
            // Taken before the check: switching off saves first and aborts after.
            let switched_off = project.switched_off();
            if !project.live().state.enabled {
                return Err(Error::invalid("Twin is disabled"));
            }
            let entries = project.clone().get().await?.entries;
            let signal = Abort::any(&[signal, switched_off, project.lifetime.clone()]);
            project.watch.look(input, &entries, &signal).await
        })
    }

    fn observe(
        &self,
        episode: TwinEpisode,
        signal: Option<Abort>,
    ) -> BoxFuture<'static, Result<Option<TwinLesson>>> {
        Box::pin(observe(self.0.clone(), episode, signal))
    }

    fn release(&self, chat_id: &str) -> BoxFuture<'static, Result<()>> {
        let agents = self.0.watch.agents();
        let chat = chat_id.to_owned();
        Box::pin(async move {
            agents.close(&chat).await;
            Ok(())
        })
    }
}

/// Checks the size first: a mask can be longer than what it hides.
fn without_secrets(mut input: TwinDelegateInput, secrets: &[String]) -> Result<TwinDelegateInput> {
    input.validate("")?;
    let mut value = serde_json::to_value(input)?;
    Redactor::new(secrets).value(&mut value);
    Ok(fl_base::json::from_value(value)?)
}

async fn observe(
    project: Arc<Project>,
    mut episode: TwinEpisode,
    signal: Option<Abort>,
) -> Result<Option<TwinLesson>> {
    let switched_off = project.switched_off();
    let (processed, known) = {
        let live = project.live();
        let is_off = !live.state.enabled || project.is_broken();
        if is_off {
            return Ok(None);
        }
        let known = live
            .state
            .entries
            .iter()
            .map(|entry| entry.candidate.clone());
        let known: Vec<_> = known.chain(live.state.candidates.iter().cloned()).collect();
        (live.state.processed.clone(), known)
    };
    episode.validate("")?;
    let secrets: Arc<[String]> = project.secrets().into();
    let Some(message) = episode_message(&episode, &secrets, &processed) else {
        return Ok(None);
    };
    let stops: Vec<Abort> = signal
        .into_iter()
        .chain([switched_off, project.lifetime.clone()])
        .collect();
    let signal = Abort::any(&stops);
    let learned = project.watch.with_fallback(&signal, |target| {
        let (secrets, signal) = (secrets.clone(), signal.clone());
        let (known, message) = (known.clone(), message.clone());
        Box::pin(async move {
            let trace: Trace = Arc::new(|_| {});
            let lesson = Lesson {
                target: &target,
                known,
                secrets: &secrets,
                toolkit: None,
                trace: &trace,
                signal: &signal,
            };
            lesson.learn(vec![message], None).await
        })
    });
    let Learned {
        additions, usage, ..
    } = learned.await?;
    let (send, added) = tokio::sync::oneshot::channel();
    // The lesson is paid for, so it is kept, also beside an import that runs.
    let keep = project.change(&Abort::new(), move |state| {
        let _ = send.send(absorb(state, &additions, false)?);
        Ok(())
    });
    keep.await?;
    let added = added.await.unwrap_or_default();
    Ok(Some(TwinLesson { added, usage }))
}

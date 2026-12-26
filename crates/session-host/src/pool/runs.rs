//! Starting runs within the limit of the workspace.

use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Error, Result, task};
use fl_events::command::RunCommand;
use fl_events::{Command, EventKind};
use fl_ports::{CommandReply, codes};
use fl_proto::actor::Actor;
use tokio::sync::oneshot;

use super::Inner;
use super::guards::Reserved;
use super::hosted::{Hosted, Slot};

impl Inner {
    /// Runs a command to its end. `editing` lets in the run that follows a change of the history.
    pub(super) async fn run(
        self: &Arc<Self>,
        command: RunCommand,
        editing: bool,
    ) -> Result<CommandReply> {
        let (hosted, _place) = self.prepare(command.session_id.as_deref(), editing).await?;
        if command.internal {
            if hosted.refuses_internal() {
                return Err(Error::invalid("The chat is busy."));
            }
        } else if command.actor != Some(Actor::Agent) && !command.background {
            // A run another agent wrote, or one from a side chat, never takes the focus of the window.
            self.lock().focus(&hosted);
        }
        hosted.handle.send(Command::Run(Box::new(command))).await
    }

    /// The handle for a run, and its place among the runs that may go on at the same time.
    async fn prepare(
        self: &Arc<Self>,
        requested: Option<&str>,
        editing: bool,
    ) -> Result<(Arc<Hosted>, Option<Reserved>)> {
        self.factory
            .before_run(requested.map(str::to_owned))
            .await?;
        let refused = |pool: &Self| {
            if editing {
                Ok(())
            } else {
                pool.refuse_editing(requested)
            }
        };
        refused(self)?;
        let existing = requested.and_then(|id| self.known(id));
        let place = match &existing {
            Some(hosted) if hosted.handle.is_busy() => None,
            _ => Some(self.reserve(requested)?),
        };
        let hosted = match (existing, requested) {
            (Some(hosted), _) => hosted,
            (None, Some(id)) => self.open(id).await?,
            (None, None) => self.fresh(true).await?,
        };
        refused(self)?;
        if let Some(place) = &place {
            let mut sessions = self.lock();
            if let Some(slot) = sessions.slots.iter_mut().find(|slot| slot.id == place.id) {
                slot.hosted = Some(Arc::clone(&hosted));
            }
        }
        Ok((hosted, place))
    }

    /// Lets one more run in. Runs that start at the same time count each other.
    pub(super) fn reserve(self: &Arc<Self>, session_id: Option<&str>) -> Result<Reserved> {
        let _admission = self
            .admission
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let open = self.registered();
        let busy: Vec<_> = open
            .into_iter()
            .filter(|(_, hosted)| hosted.handle.is_busy())
            .collect();
        let limit = self.factory.max_active();
        let mut sessions = self.lock();
        let starting = sessions.slots.iter().filter(|slot| {
            // A second run of the same session is for the session to refuse.
            (slot.session.is_none() || slot.session.as_deref() != session_id)
                && !slot.hosted.as_ref().is_some_and(|starting| {
                    busy.iter().any(|(_, hosted)| Arc::ptr_eq(hosted, starting))
                })
        });
        let running = busy.len() + starting.count();
        if running >= limit {
            return Err(Error::new(
                codes::TASK_LIMIT,
                format!(
                    "{running} tasks are already running (sessions.maxConcurrent limit). \
                     Wait for one to finish or stop it."
                ),
            ));
        }
        let id = sessions.next();
        let session = session_id.map(str::to_owned);
        sessions.slots.push(Slot {
            id,
            session,
            hosted: None,
        });
        Ok(Reserved {
            pool: Arc::clone(self),
            id,
        })
    }

    /// Goes on with an interrupted session. True means that the run started, not that somebody
    /// plans it. It never comes to the front and never adds a second task.
    pub(super) async fn resume(
        self: &Arc<Self>,
        session_id: &str,
        prompt: String,
        allowed: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<bool> {
        if !allowed() {
            return Ok(false);
        }
        let (hosted, place) = self.prepare(Some(session_id), false).await?;
        if !allowed() || hosted.handle.is_busy() {
            return Ok(false);
        }
        let (tell, started) = oneshot::channel();
        let tell = Mutex::new(Some(tell));
        let events = hosted.handle.subscribe(Arc::new(move |event| {
            let event = match &event.kind {
                EventKind::WorkerEvent { event } => event,
                _ => event,
            };
            if let EventKind::SessionStarted(started) = &event.kind {
                let tell = tell.lock().unwrap_or_else(PoisonError::into_inner).take();
                if let Some(tell) = tell {
                    let _ = tell.send(started.resumed == Some(true));
                }
            }
        }));
        let run = hosted.handle.send(Command::Run(Box::new(RunCommand {
            prompt,
            session_id: Some(session_id.into()),
            resumed: true,
            ..RunCommand::default()
        })));
        let (ended, end) = oneshot::channel::<()>();
        task::spawn(
            "resumed run",
            Box::pin(async move {
                let _place = place;
                // The session tells about a failure itself.
                let _ = run.await;
                drop(ended);
            }),
        );
        let started = tokio::select! {
            biased;
            started = started => started.unwrap_or(false),
            _ = end => false,
        };
        drop(events);
        Ok(started)
    }
}

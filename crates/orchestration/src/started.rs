//! Runs that matter to others from the moment they really start.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::{BoxFuture, Error, Result, task};
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::context_reference::ContextReference;
use fl_events::queue::QueueItemMode;
use fl_events::{Command, EventKind, RoutedCommand};
use fl_ports::{SessionPool, Subscription};
use fl_proto::actor::Actor;
use tokio::sync::oneshot;

/// A session tells its end before it decides whether a queued message or notice starts it again.
pub(crate) const SETTLE: Duration = Duration::from_millis(20);

type Tell = Arc<Mutex<Option<oneshot::Sender<()>>>>;

/// Waits for the next start of a run of one chat.
pub(crate) struct StartWatch {
    /// True once a run started, false when the watch ended before.
    pub(crate) begun: BoxFuture<'static, bool>,
    pub(crate) watch: Watching,
}

/// Listens until it is ended or dropped.
pub(crate) struct Watching {
    tell: Tell,
    _events: Subscription,
}

impl Watching {
    /// Nothing that starts later counts.
    pub(crate) fn end(self) {
        self.tell
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

pub(crate) fn watch_start(pool: &dyn SessionPool, chat: &str) -> StartWatch {
    let (tell, begun) = oneshot::channel();
    let tell: Tell = Arc::new(Mutex::new(Some(tell)));
    let (teller, chat) = (Arc::clone(&tell), chat.to_owned());
    let events = pool.subscribe(Arc::new(move |event| {
        if matches!(event.kind, EventKind::SessionStarted(_)) && event.session_id == chat {
            let tell = teller.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(tell) = tell {
                let _ = tell.send(());
            }
        }
    }));
    let begun = Box::pin(async move { begun.await.is_ok() });
    StartWatch {
        begun,
        watch: Watching {
            tell,
            _events: events,
        },
    }
}

/// Sends a run and resolves as soon as it has really started; the run itself goes on.
/// Fails when it ends or fails without ever starting.
pub(crate) fn start_run(
    pool: Arc<dyn SessionPool>,
    chat: &str,
    run: RunCommand,
) -> BoxFuture<'static, Result<()>> {
    let StartWatch { begun, watch } = watch_start(&*pool, chat);
    let command = Command::Run(Box::new(run));
    let command = RoutedCommand {
        session_id: Some(chat.to_owned()),
        command,
    };
    let (tell, ended) = oneshot::channel();
    let work = Box::pin(async move {
        let error = match pool.send(command).await {
            Ok(reply) => {
                let summary = reply.into_run().map(|run| run.summary);
                let summary = summary.filter(|summary| !summary.is_empty());
                Error::internal(summary.unwrap_or_else(|| "The chat did not start.".to_owned()))
            }
            Err(error) => error,
        };
        let _ = tell.send(error);
    });
    task::spawn("led run", work);
    Box::pin(async move {
        let result = tokio::select! {
            biased;
            _ = begun => Ok(()),
            error = ended => {
                Err(error.unwrap_or_else(|_| Error::internal("The chat did not start.")))
            }
        };
        watch.end();
        result
    })
}

/// Gives a chat the words of another one: a working chat reads them at its next step, an idle one
/// starts another run.
pub(crate) async fn hand_over(
    pool: Arc<dyn SessionPool>,
    from: &str,
    chat: &str,
    text: String,
    contexts: Option<Vec<ContextReference>>,
    busy: bool,
) -> Result<()> {
    let (actor, orchestrator) = (Some(Actor::Agent), Some(from.to_owned()));
    if !busy {
        let run = RunCommand {
            prompt: text,
            actor,
            orchestrator,
            contexts,
            ..RunCommand::default()
        };
        return start_run(pool, chat, run).await;
    }
    let mode = Some(QueueItemMode::Steer);
    let command = QueueAdd {
        text,
        mode,
        actor,
        orchestrator,
        contexts,
        ..QueueAdd::default()
    };
    let command = Command::QueueAdd(Box::new(command));
    pool.send(RoutedCommand {
        session_id: Some(chat.to_owned()),
        command,
    })
    .await
    .map(drop)
}

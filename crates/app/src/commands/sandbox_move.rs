//! Moving a chat to the folder that its sandbox record names by now.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fl_base::{BoxFuture, Error, Result, task};
use fl_events::command::RunCommand;
use fl_events::event::ErrorEvent;
use fl_events::{Command, Event, EventKind, RoutedCommand, RunStopReason};
use fl_policy::{Hold, set_hold};
use fl_ports::Subscription;

use crate::service::AppService;

const SETTLE: Duration = Duration::from_millis(200);

/// What a chat is told once it moved, and where it is now.
pub(super) struct Arrival {
    pub notice: String,
    pub folder: PathBuf,
}

/// Work that runs once the old folder is let go.
pub(super) type Arrive = BoxFuture<'static, Result<Arrival>>;

/// Running subagents and background commands belong to the folder the chat would leave.
pub(super) fn nothing_runs(app: &AppService, session_id: &str) -> Result<()> {
    let activity = app.pool.activity();
    let own = activity.iter().find(|entry| entry.session_id == session_id);
    if own.is_some_and(|entry| entry.peek.jobs > 0) {
        return Err(Error::invalid(
            "Subagents or background commands are still running in this folder. Wait for them or \
             stop them, then try again.",
        ));
    }
    Ok(())
}

async fn relocate(app: &AppService, id: &str, arrive: Arrive, carry_on: bool) -> Result<()> {
    app.pool.flush(Some(id.to_owned())).await?;
    app.pool.close(id.to_owned()).await?;
    set_hold(id, Hold::Move, false);
    let arrival = arrive.await?;
    if let Some(source) = &app.source {
        source.git.changed(&arrival.folder);
    }
    if carry_on {
        let run = RunCommand {
            prompt: arrival.notice,
            session_id: Some(id.to_owned()),
            internal: true,
            ..RunCommand::default()
        };
        let command = RoutedCommand {
            session_id: Some(id.to_owned()),
            command: Command::Run(Box::new(run)),
        };
        app.pool.send(command).await?;
    }
    Ok(())
}

/// How the run of a chat ended, when the event says so.
fn finish(event: &Event, session_id: &str) -> Option<RunStopReason> {
    let inner = match &event.kind {
        EventKind::WorkerEvent { event } => &event.kind,
        kind => kind,
    };
    match inner {
        EventKind::SessionFinished { result } if event.session_id == session_id => {
            Some(result.stop_reason)
        }
        _ => None,
    }
}

/// Moves the chat, or leaves that for the end of its run: the folder of a run is fixed when it
/// starts. Until then the chat may change nothing, and then it goes on by itself. Tells when.
pub(super) async fn move_chat(
    app: Arc<AppService>,
    id: String,
    arrive: Arrive,
) -> Result<&'static str> {
    // A run the user stopped, or one that failed, does not go on by itself.
    let carry_on = Arc::new(AtomicBool::new(false));
    // Listening starts before the look at the chat, so that no end is missed in between.
    let subscription: Subscription = {
        let (carry_on, id) = (carry_on.clone(), id.clone());
        app.pool.subscribe(Arc::new(move |event: &Event| {
            if let Some(reason) = finish(event, &id) {
                let goes_on = matches!(reason, RunStopReason::Done | RunStopReason::End);
                carry_on.store(goes_on, Ordering::SeqCst);
            }
        }))
    };
    if !app.pool.busy(&id) {
        drop(subscription);
        relocate(&app, &id, arrive, false).await?;
        return Ok("now");
    }
    set_hold(&id, Hold::Move, true);
    task::spawn(
        "move chat",
        Box::pin(async move {
            // Asking beats waiting for the end of the run: a chat is still busy for a moment after
            // it. Quiet has to last, because a queued message starts the next run at once.
            let mut quiet = 0;
            while quiet < 2 {
                tokio::time::sleep(SETTLE).await;
                quiet = if app.pool.busy(&id) { 0 } else { quiet + 1 };
            }
            drop(subscription);
            let moved = relocate(&app, &id, arrive, carry_on.load(Ordering::SeqCst)).await;
            set_hold(&id, Hold::Move, false);
            if let Err(error) = moved {
                app.pool.publish(Event::new(
                    &id,
                    EventKind::Error(Box::new(ErrorEvent {
                        code: "move_failed".into(),
                        message: error.to_string(),
                        ..ErrorEvent::default()
                    })),
                ));
            }
        }),
    );
    Ok("next_turn")
}

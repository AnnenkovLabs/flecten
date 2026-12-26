//! The journal and the queue on disk.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, Error, Result};
use fl_events::queue::{NewQueueItem, QueueItemMode, RunQueue};
use fl_events::{Event, EventKind};
use fl_ports::{PersistEvent, SaveQueue};
use fl_session::{SessionPersistence, is_persistent_event};

use crate::support::{Chat, Gate, Model, lock};

type Log = Arc<Mutex<Vec<String>>>;

/// Writers that note what they wrote; events wait for the gate and fail while `broken`.
fn disk(log: &Log, gate: &Gate, broken: &Arc<AtomicBool>) -> (PersistEvent, SaveQueue) {
    let (events, queues) = (log.clone(), log.clone());
    let (gate, broken) = (gate.clone(), broken.clone());
    let write: PersistEvent = Arc::new(move |event| {
        let (events, gate, broken) = (events.clone(), gate.clone(), broken.clone());
        Box::pin(async move {
            gate.cancelled().await;
            if broken.load(Ordering::Relaxed) {
                return Err(Error::internal("disk full"));
            }
            lock(&events).push(event.kind.name().to_owned());
            Ok(())
        })
    });
    let save: SaveQueue = Arc::new(move |id, queue| {
        lock(&queues).push(format!("{id}: {}", queue.items.len()));
        Box::pin(async { Ok(()) })
    });
    (write, save)
}

fn turn(number: u64) -> Event {
    Event::new("s", EventKind::TurnStarted { turn: number })
}

#[tokio::test]
async fn a_queue_reaches_the_disk_after_the_event_about_its_message() {
    let (log, gate) = (Log::default(), Gate::new());
    let (write, save) = disk(&log, &gate, &Arc::default());
    let journal = SessionPersistence::new(Some(write), Some(save), Arc::new(|_| {}));
    journal.event(turn(1));
    let saved = journal.queue("s", RunQueue::default().serialize());
    tokio::task::yield_now().await;
    assert!(lock(&log).is_empty());
    gate.cancel();
    saved.await.unwrap();
    assert_eq!(*lock(&log), ["turn.started", "s: 0"]);
}

#[tokio::test]
async fn a_failed_write_is_told_once_and_nothing_is_lost_when_the_disk_works_again() {
    let (log, gate, broken) = (Log::default(), Gate::new(), Arc::new(AtomicBool::new(true)));
    gate.cancel();
    let (write, save) = disk(&log, &gate, &broken);
    let errors = Log::default();
    let told = errors.clone();
    let on_error = Arc::new(move |error: Error| lock(&told).push(error.message));
    let journal = SessionPersistence::new(Some(write), Some(save), on_error);
    journal.event(turn(1));
    journal.event(turn(2));
    let queue = journal.queue("s", RunQueue::default().serialize());
    assert_eq!(queue.await.unwrap_err().message, "disk full");
    assert!(
        lock(&log).is_empty(),
        "the queue waits for the event before it"
    );
    assert_eq!(*lock(&errors), ["disk full"]);
    broken.store(false, Ordering::Relaxed);
    journal.flush().await.unwrap();
    assert_eq!(*lock(&log), ["turn.started", "turn.started", "s: 0"]);
}

#[tokio::test]
async fn a_run_answers_after_its_events_and_the_queue_of_the_chat_is_saved() {
    let model = Model::plain();
    let (log, gate) = (Log::default(), Gate::new());
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        let (write, save) = disk(&log, &gate, &Arc::default());
        options.session_id = Some("s-1".into());
        options.on_event = Some(write);
        options.save_queue = Some(save);
    });
    gate.cancel();
    chat.add("q1", "later", Some(QueueItemMode::Queue))
        .await
        .unwrap();
    assert_eq!(lock(&log)[0], "s-1: 1");
    chat.run("now").await;
    chat.session.flush().await.unwrap();
    let log = lock(&log).clone();
    let started = log.iter().filter(|line| *line == "session.started").count();
    assert!(started >= 1, "{log:?}");
    assert!(!log.iter().any(|line| line == "message.delta"), "{log:?}");
}

#[tokio::test]
async fn a_disk_that_fails_stops_the_run() {
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        let failing: PersistEvent = Arc::new(|_| -> BoxFuture<'static, Result<()>> {
            Box::pin(async { Err(Error::internal("disk full")) })
        });
        options.on_event = Some(failing);
    });
    let result = chat.run("now").await;
    assert_eq!(result.stop_reason, fl_events::RunStopReason::Stopped);
    let told = chat
        .events()
        .into_iter()
        .find_map(|event| match event.kind {
            EventKind::Error(error) => Some((error.code, error.message)),
            _ => None,
        });
    let expected = (
        "log_failed".into(),
        "Could not save session: disk full".into(),
    );
    assert_eq!(told, Some(expected));
    assert!(model.requests().is_empty());
}

#[test]
fn only_what_a_reopened_chat_needs_is_written() {
    assert!(is_persistent_event(&turn(1)));
    let delta = EventKind::MessageDelta { text: "a".into() };
    assert!(!is_persistent_event(&Event::new("s", delta)));
    let mut queue = RunQueue::default();
    let item = NewQueueItem {
        text: "keep".into(),
        ..NewQueueItem::default()
    };
    queue.add(item).unwrap();
    assert_eq!(queue.serialize().items.len(), 1);
}

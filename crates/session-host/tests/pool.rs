use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use fl_base::codes::CANCELLED;
use fl_events::Command;
use fl_events::command::RunCommand;
use fl_ports::codes::TASK_LIMIT;
use fl_ports::{CommandReply, SessionPool};
use fl_proto::session_state::ApprovalChoice;
use fl_session_host::Pool;
use serde_json::json;
use tokio::task::JoinHandle;

use crate::support::{delta, until};
use crate::world::{World, listen, queued, run, stop, to};

type Sent = JoinHandle<fl_base::Result<CommandReply>>;

fn send(pool: &Arc<Pool>, command: fl_events::RoutedCommand) -> Sent {
    tokio::spawn(pool.send(command))
}

fn stop_reason(reply: CommandReply) -> &'static str {
    reply.into_run().unwrap().stop_reason.as_str()
}

async fn waits(pool: &Pool, tasks: usize) {
    until("the tasks ask", || {
        pool.activity()
            .iter()
            .filter(|task| task.peek.approvals == 1)
            .count()
            == tasks
    })
    .await;
}

#[tokio::test]
async fn an_answer_finds_its_task_after_another_came_to_the_front() {
    let world = World::new(None, Vec::new());
    world.asks.store(true, SeqCst);
    let pool = world.pool();
    let first = send(&pool, run(Some("s_a"), "task a"));
    waits(&pool, 1).await;
    let second = send(&pool, run(Some("s_b"), "task b"));
    waits(&pool, 2).await;
    assert_eq!(pool.focused().as_deref(), Some("s_b"));
    assert!(pool.waits_for("a_s_a"));

    let answer = Command::ApprovalRespond {
        id: "a_s_a".into(),
        decision: ApprovalChoice::AllowOnce,
        feedback: None,
    };
    pool.send(to(None, answer)).await.unwrap();
    assert_eq!(stop_reason(first.await.unwrap().unwrap()), "end");
    assert!(pool.busy("s_b") && !pool.busy("s_a"));

    let third = send(&pool, run(Some("s_a"), "again"));
    waits(&pool, 2).await;
    let ids = vec!["a_s_b".to_owned(), "a_s_a".to_owned()];
    let reply = pool
        .send(to(None, Command::ApprovalAllowAll { ids }))
        .await
        .unwrap();
    assert_eq!(reply, CommandReply::Json(json!(["a_s_b", "a_s_a"])));
    second.await.unwrap().unwrap();
    third.await.unwrap().unwrap();
    assert!(!pool.is_busy());
}

#[tokio::test]
async fn runs_beyond_the_limit_are_refused_also_when_they_start_together() {
    let world = World::new(None, Vec::new());
    world.asks.store(true, SeqCst);
    world.max_active.store(1, SeqCst);
    let pool = world.pool();
    let hold = Arc::clone(&world.making).lock_owned().await;
    let both = [
        send(&pool, run(None, "task a")),
        send(&pool, run(None, "task b")),
    ];
    tokio::time::sleep(Duration::from_millis(20)).await;
    drop(hold);
    waits(&pool, 1).await;
    let busy = pool.send(run(Some("s_new"), "task c")).await.unwrap_err();
    assert_eq!(busy.code, TASK_LIMIT);
    assert_eq!(
        busy.message,
        "1 tasks are already running (sessions.maxConcurrent limit). \
         Wait for one to finish or stop it."
    );
    pool.send(stop(None)).await.unwrap();
    let mut refused = 0;
    for run in both {
        refused += usize::from(run.await.unwrap().is_err());
    }
    assert_eq!(refused, 1);
    world.asks.store(false, SeqCst);
    pool.send(run(Some("s_new"), "task c")).await.unwrap();
}

#[tokio::test]
async fn a_task_is_busy_and_stays_open_while_its_run_is_prepared() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    let hold = Arc::clone(&world.preparing).lock_owned().await;
    pool.send(to(Some("s_first"), Command::Status))
        .await
        .unwrap();
    let running = send(&pool, run(Some("s_first"), "go"));
    until("the run is known", || pool.is_busy()).await;
    for index in 0..20 {
        pool.send(to(Some(&format!("s_{index}")), Command::Status))
            .await
            .unwrap();
    }
    assert!(
        !world
            .evicted
            .lock()
            .unwrap()
            .contains(&"s_first".to_owned())
    );
    drop(hold);
    running.await.unwrap().unwrap();
    assert!(!pool.is_busy());
}

#[tokio::test]
async fn the_longest_unused_idle_sessions_are_closed_but_never_a_working_one() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    for index in 0..12 {
        pool.send(to(Some(&format!("s_{index}")), Command::Status))
            .await
            .unwrap();
        world.session("s_0").subagent.store(true, SeqCst);
    }
    until("sessions are closed", || {
        world.evicted.lock().unwrap().len() == 3
    })
    .await;
    assert_eq!(*world.evicted.lock().unwrap(), ["s_1", "s_2", "s_3"]);
    assert!(world.session("s_1").disposed.load(SeqCst));
    assert_eq!(pool.activity().len(), 9);
    assert!(pool.busy("s_0"));
}

#[tokio::test]
async fn a_recovery_leaves_alone_what_the_user_touched() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    let first = pool.begin_recovery();
    let watch = pool.begin_recovery();
    assert!(!first.untouched("s_other"), "only the last recovery counts");
    pool.close("s_closed".into()).await.unwrap();
    pool.send(run(Some("s_run"), "go")).await.unwrap();
    pool.send(stop(Some("s_stop"))).await.unwrap();
    drop(pool.hold_history("s_edit".into()).await.unwrap());
    for id in ["s_closed", "s_run", "s_stop", "s_edit"] {
        assert!(!watch.untouched(id), "{id}");
    }
    assert!(watch.untouched("s_other"));
}

#[tokio::test]
async fn an_interrupted_task_goes_on_behind_the_task_in_front() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    pool.send(run(Some("s_front"), "go")).await.unwrap();
    world.asks.store(true, SeqCst);
    let resume = |allowed: bool| {
        pool.resume(
            "s_lost".into(),
            "/continue".into(),
            Arc::new(move || allowed),
        )
    };
    assert!(!resume(false).await.unwrap());
    assert!(resume(true).await.unwrap());
    assert!(pool.busy("s_lost"));
    assert_eq!(pool.focused().as_deref(), Some("s_front"));
    assert!(!resume(true).await.unwrap(), "it goes on already");
    world.max_active.store(1, SeqCst);
    let more = pool
        .resume("s_more".into(), "/continue".into(), Arc::new(|| true))
        .await;
    assert_eq!(more.unwrap_err().code, TASK_LIMIT);
    pool.dispose().await;

    let pool = world.pool();
    *world.refuses.lock().unwrap() = Some("no model".into());
    let failed = pool.resume("s_lost".into(), "/continue".into(), Arc::new(|| true));
    assert!(!failed.await.unwrap());
}

#[tokio::test]
async fn a_closed_project_starts_nothing_that_was_still_prepared() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    let hold = Arc::clone(&world.making).lock_owned().await;
    let late = send(&pool, run(None, "go"));
    until("the run is known", || pool.is_busy()).await;
    pool.dispose().await;
    drop(hold);
    assert_eq!(late.await.unwrap().unwrap_err().code, CANCELLED);
    let sessions = world.sessions.lock().unwrap();
    assert!(sessions.iter().all(|session| session.disposed.load(SeqCst)));
    assert!(
        sessions
            .iter()
            .all(|session| session.commands.lock().unwrap().is_empty())
    );
}

#[tokio::test]
async fn a_chat_that_was_not_used_yet_gets_new_options_and_is_used_once() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    pool.send(to(None, Command::Status)).await.unwrap();
    pool.send(run(Some("s_front"), "go")).await.unwrap();
    pool.update(Arc::new(|_, _| ()));
    assert_eq!(world.sessions.lock().unwrap()[0].updates.load(SeqCst), 1);
    pool.send(run(None, "go")).await.unwrap();
    pool.send(run(Some("s_front"), "go")).await.unwrap();
    pool.send(run(None, "go")).await.unwrap();
    let ids: Vec<_> = pool
        .activity()
        .into_iter()
        .map(|task| task.session_id)
        .collect();
    assert_eq!(world.made(), ids.len());
}

#[tokio::test]
async fn messages_for_the_queue_keep_their_order() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    let sent: Vec<_> = (0..20)
        .map(|index| pool.send(queued("s_q", &index.to_string())))
        .collect();
    // Polled in reverse, so only the order of the calls can be right.
    for added in sent.into_iter().rev() {
        added.await.unwrap();
    }
    let commands = world.session("s_q").commands.lock().unwrap().clone();
    let texts = commands.iter().map(|command| match command {
        Command::QueueAdd(add) => add.text.clone(),
        other => panic!("{other:?}"),
    });
    assert_eq!(
        texts.collect::<Vec<_>>(),
        (0..20).map(|n| n.to_string()).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn a_chat_with_an_open_terminal_opens_again_after_its_history_changed() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    for (terminal, made) in [(false, 1), (true, 3)] {
        pool.send(run(Some("s_a"), "go")).await.unwrap();
        world.session("s_a").terminal.store(terminal, SeqCst);
        let before = world.made();
        drop(pool.hold_history("s_a".into()).await.unwrap());
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert_eq!(world.made(), if terminal { before + 1 } else { before });
        assert_eq!(world.made(), made);
    }
}

#[tokio::test]
async fn a_history_changes_only_while_the_chat_is_idle_and_nobody_else_changes_it() {
    let world = World::new(None, Vec::new());
    let pool = world.pool();
    pool.send(run(Some("s_a"), "go")).await.unwrap();
    world.session("s_a").queue.store(1, SeqCst);
    let Err(busy) = pool.hold_history("s_a".into()).await else {
        panic!("held a busy chat")
    };
    assert_eq!(
        busy.message,
        "Finish or stop the current work and clear queued messages before editing history"
    );
    world.session("s_a").queue.store(0, SeqCst);
    let before = world.session("s_a");
    let hold = pool.hold_history("s_a".into()).await.unwrap();
    assert!(before.disposed.load(SeqCst));
    assert!(pool.is_busy());
    for command in [run(Some("s_a"), "go"), stop(Some("s_a"))] {
        let refused = pool.send(command).await.unwrap_err();
        assert_eq!(refused.message, "Conversation history is changing");
    }
    let second = pool.hold_history("s_a".into()).await;
    assert_eq!(
        second.err().unwrap().message,
        "Conversation history is changing"
    );
    let command = RunCommand {
        session_id: Some("s_a".into()),
        ..RunCommand::default()
    };
    assert_eq!(
        hold.run(command)
            .await
            .unwrap()
            .unwrap()
            .stop_reason
            .as_str(),
        "end"
    );
    drop(hold);
    pool.send(run(Some("s_a"), "go")).await.unwrap();
}

#[tokio::test]
async fn a_key_that_arrives_in_pieces_reaches_neither_a_window_nor_the_replay() {
    let world = World::new(None, vec!["opaque credential".into()]);
    world.asks.store(true, SeqCst);
    let pool = world.pool();
    let (events, _subscription) = listen(&pool);
    let running = send(&pool, run(Some("s_a"), "go"));
    waits(&pool, 1).await;
    let session = world.session("s_a");
    for text in ["say opaque ", "credential now"] {
        session.tell(delta("s_a", text)).await;
    }
    let replay = pool.replay("s_a");
    assert!(replay.running);
    pool.send(stop(Some("s_a"))).await.unwrap();
    running.await.unwrap().unwrap();
    let heard = events.lock().unwrap();
    let texts = heard.iter().filter_map(|event| match &event.kind {
        fl_events::EventKind::MessageDelta { text } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(texts.collect::<String>(), "say [redacted] now");
    let told = serde_json::to_string(&(&*heard, &replay, &pool.replay("s_a"))).unwrap();
    assert!(!told.contains("credential"), "{told}");
}

#[tokio::test]
async fn what_the_user_does_in_a_summary_reaches_the_model_when_the_summary_said_so() {
    let world = World::new(None, vec!["opaque credential".into()]);
    let pool = world.pool();
    let act = |summary: &str, event: serde_json::Value| {
        pool.receive_summary_interaction("s_a", summary, serde_json::from_value(event).unwrap());
    };
    let configure = |when: serde_json::Value| json!({ "kind": "configure", "delivery": when });
    let capture =
        |name: &str, value: &str| json!({ "kind": "capture", "name": name, "value": value });
    act("early", configure(json!({ "when": "next-message" })));
    act("early", capture("lost", "the chat is not open"));
    pool.send(run(Some("s_a"), "go")).await.unwrap();
    let session = world.session("s_a");

    act("later", configure(json!({ "when": "next-message" })));
    act("later", capture("choice", "opaque credential"));
    let context = pool.take_summary_context("s_a").unwrap();
    assert_eq!(
        context.text,
        r#"{"summaryId":"later","name":"choice","value":"[redacted]"}"#
    );
    assert_eq!(context.source, "HTML summary");
    assert!(
        pool.take_summary_context("s_a").is_none(),
        "it is told once"
    );

    act("button", configure(json!({ "when": "on-action" })));
    act("button", capture("size", "large"));
    assert_eq!(
        session.commands.lock().unwrap().len(),
        1,
        "nothing was pressed yet"
    );
    // A run in progress ends first.
    world.asks.store(true, SeqCst);
    let working = send(&pool, run(Some("s_a"), "go"));
    waits(&pool, 1).await;
    act("button", json!({ "kind": "trigger" }));
    world.asks.store(false, SeqCst);
    pool.send(to(
        None,
        Command::ApprovalAllowAll {
            ids: vec!["a_s_a".into()],
        },
    ))
    .await
    .unwrap();
    working.await.unwrap().unwrap();
    until("the model is woken", || {
        session.commands.lock().unwrap().len() == 4
    })
    .await;
    let last = session.commands.lock().unwrap().last().cloned().unwrap();
    let Command::Run(wake) = last else {
        panic!("{last:?}")
    };
    assert!(wake.internal && wake.summary_wake);
    assert!(
        wake.contexts.unwrap()[0]
            .text
            .contains(r#""name":"size","value":"large""#)
    );

    act(
        "timed",
        configure(json!({ "when": "after-first-interaction", "delayMs": 1000 })),
    );
    act("timed", capture("late", "yes"));
    pool.send(stop(Some("s_a"))).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        session.commands.lock().unwrap().len(),
        5,
        "a stop drops what was not told yet"
    );
    act("timed", capture("late", "again"));
    until("the time is over", || {
        session.commands.lock().unwrap().len() == 6
    })
    .await;
}

use std::time::Duration;

use fl_base::Abort;
use fl_delegation::subagents::{MAX_COMPLETED_SUBAGENTS, SubagentTasks};
use fl_events::{Event, EventKind};
use fl_ports::{ChatRequest, ChatRequestOperation, SubagentHost, SubagentState};
use fl_proto::subagents::SubagentUpdate;

use crate::support::Fixture;

const LONG: Duration = Duration::from_secs(60);

fn finished(events: &[EventKind]) -> Vec<bool> {
    let ends = events.iter().filter_map(|event| match event {
        EventKind::SubagentFinished { cancelled, .. } => Some(*cancelled),
        _ => None,
    });
    ends.collect()
}

fn journal(fixture: &Fixture) -> Vec<Event> {
    let events = fixture.events.all().into_iter();
    events.map(|kind| Event::new("chat", kind)).collect()
}

#[tokio::test]
async fn an_end_is_announced_once_and_a_result_that_was_taken_is_not() {
    let f = Fixture::new();
    let milo = f.start("first");
    let lumi = f.start("second");
    assert_eq!(
        (milo.info.name.as_str(), lumi.info.name.as_str()),
        ("Milo", "Lumi")
    );
    assert_eq!((milo.state, f.tasks.running()), (SubagentState::Running, 2));
    f.running(2).await;
    f.release();
    let taken = f.tasks.wait("Milo", LONG, Abort::new()).await.unwrap();
    assert_eq!(taken.state, SubagentState::Succeeded);
    assert_eq!(taken.result.unwrap().summary, r#"{"summary":"done"}"#);
    assert_eq!(f.tasks.inbox().notices(), "");
    f.release();
    while f.tasks.running() > 0 {
        tokio::task::yield_now().await;
    }
    let notice = f.tasks.inbox().notices();
    assert!(notice.contains("Lumi") && notice.contains("scout") && notice.ends_with("succeeded"));
    assert_eq!(f.tasks.inbox().notices(), "");
    assert_eq!(finished(&f.events.all()), [false, false]);
}

#[tokio::test]
async fn a_wait_ends_with_its_time_its_signal_a_pause_or_a_message() {
    let f = Fixture::new();
    let milo = f.start("work");
    let wait = |time, signal| f.tasks.wait("Milo", time, signal);
    let short = wait(Duration::from_millis(5), Abort::new()).await.unwrap();
    assert_eq!(short.state, SubagentState::Running);
    let stopped = Abort::new();
    stopped.cancel();
    assert_eq!(
        wait(LONG, stopped).await.unwrap().state,
        SubagentState::Running
    );
    assert!(f.tasks.pause("Milo", true));
    assert_eq!(
        wait(LONG, Abort::new()).await.unwrap().state,
        SubagentState::Paused
    );
    assert!(f.tasks.pause("Milo", false));
    f.running(1).await;
    let chat = f.requests.lock().unwrap()[0].chat.clone().unwrap();
    let ask = ChatRequest {
        operation: ChatRequestOperation::Send,
        id: Some("parent".into()),
        message: Some("Which file?".into()),
        reply_to: None,
        before: None,
        limit: None,
        timeout_ms: None,
    };
    let (waited, sent) = tokio::join!(wait(LONG, Abort::new()), chat.execute(ask, Abort::new()));
    assert!(sent.is_ok());
    assert_eq!(waited.unwrap().state, SubagentState::Running);
    assert!(f.tasks.inbox().notices().contains("Which file?"));
    // The end of a review comes whatever messages arrive meanwhile.
    f.release();
    assert!(f.tasks.finish(&milo.info.id).await.unwrap().ok);
    assert_eq!(f.tasks.inbox().notices(), "");
    let unknown = f.tasks.wait("Ghost", LONG, Abort::new()).await.unwrap_err();
    assert_eq!(unknown.message, "Unknown subagent. Use operation=list.");
}

#[tokio::test]
async fn a_stop_counts_at_once_and_only_once() {
    let f = Fixture::new();
    let (first, second) = (f.start("a"), f.start("b"));
    f.running(2).await;
    assert!(f.tasks.stop(&first.info.id) && !f.tasks.stop(&first.info.id));
    assert_eq!(
        (f.tasks.running(), f.tasks.stop_all(), f.tasks.running()),
        (1, 1, 0)
    );
    assert_eq!(f.tasks.stop_all(), 0);
    let states: Vec<_> = f.tasks.list().as_array().unwrap().to_vec();
    assert!(states.iter().all(|task| task["state"] == "stopped"));
    for id in [&first.info.id, &second.info.id] {
        f.tasks.finish(id).await.unwrap();
    }
    assert_eq!(finished(&f.events.all()), [true, true]);
}

#[tokio::test]
async fn a_deleted_subagent_is_gone_also_after_the_chat_is_opened_again() {
    let f = Fixture::new();
    f.start("a");
    f.start("b");
    f.running(2).await;
    f.tasks.pause("Milo", true);
    f.tasks.delete("Milo").await.unwrap();
    assert!(f.tasks.get("Milo").is_none());
    assert_eq!(f.tasks.running(), 1);
    let again = SubagentTasks::for_session(f.events.sink(), &journal(&f), "chat");
    let list = again.list();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(
        (&list[0]["name"], &list[0]["state"]),
        (&"Lumi".into(), &"stopped".into())
    );
    assert_eq!(list[0]["result"]["error"], "Interrupted child session.");
    assert_eq!(
        (again.running(), again.inbox().notices()),
        (0, String::new())
    );
    f.tasks.dispose().await;
    assert_eq!(f.tasks.list(), serde_json::json!([]));
}

#[tokio::test]
async fn the_names_go_on_after_those_of_the_journal() {
    let mut f = Fixture::new();
    f.start("a");
    f.tasks.dispose().await;
    f.tasks = SubagentTasks::for_session(f.events.sink(), &journal(&f), "chat");
    assert_eq!(f.tasks.get("Milo").unwrap().state, SubagentState::Stopped);
    assert_eq!(f.start("b").info.name, "Lumi");
}

#[tokio::test]
async fn old_ends_are_forgotten_but_never_one_the_parent_has_not_heard_of() {
    let f = Fixture::new();
    let early = f.start("early and long");
    let mut later = Vec::new();
    for index in 0..MAX_COMPLETED_SUBAGENTS + 2 {
        later.push(f.start(&format!("task {index}")));
    }
    f.running(later.len() + 1).await;
    for task in &later {
        f.tasks.stop(&task.info.id);
        f.tasks.finish(&task.info.id).await.unwrap();
    }
    assert!(
        f.tasks.get(&later[0].info.id).is_none(),
        "the first end is forgotten"
    );
    let last = &later[later.len() - 1].info.id;
    assert!(f.tasks.get(last).is_some());
    f.release();
    while f.tasks.running() > 0 {
        tokio::task::yield_now().await;
    }
    let kept = f.tasks.get(&early.info.id).expect("its end was just now");
    assert_eq!(kept.state, SubagentState::Succeeded);
    assert!(f.tasks.inbox().notices().contains("succeeded"));
    assert_eq!(
        f.tasks.list().as_array().unwrap().len(),
        MAX_COMPLETED_SUBAGENTS
    );
}

#[tokio::test]
async fn a_compaction_lets_the_parent_hear_again_who_runs() {
    let f = Fixture::new();
    f.start("a");
    assert_eq!(f.tasks.inbox().notices(), "");
    f.tasks.refresh_roster();
    assert!(f.tasks.inbox().notices().ends_with("running"));
}

#[tokio::test]
async fn events_of_a_child_carry_the_id_of_its_session() {
    let f = Fixture::new();
    let task = f.start("a");
    f.running(1).await;
    let request = f.requests.lock().unwrap()[0].clone();
    let session_id = request.session_id.unwrap();
    (request.on_event.unwrap())(EventKind::SubagentUpdate {
        update: SubagentUpdate::Pause { paused: true },
    });
    let events = f.events.all();
    let Some(EventKind::SubagentEvent { id, event }) = events.last() else {
        panic!("an event")
    };
    assert_eq!((id, &event.session_id), (&task.info.id, &session_id));
}

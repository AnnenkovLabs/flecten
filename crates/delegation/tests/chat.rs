use std::sync::Arc;

use fl_base::Abort;
use fl_delegation::subagents::SubagentTasks;
use fl_events::Event;
use fl_ports::{ChatRequest, ChatRequestOperation as Op, ChildChat, Mailbox, SubagentHost};
use fl_proto::subagents::{ChatPost, ChatTarget};
use serde_json::Value;

use crate::support::Fixture;

const DISABLED: &str = "Peer messaging is disabled.";

fn request(operation: Op, id: &str) -> ChatRequest {
    ChatRequest {
        operation,
        id: (!id.is_empty()).then(|| id.to_owned()),
        message: None,
        reply_to: None,
        before: None,
        limit: None,
        timeout_ms: None,
    }
}

fn text(id: &str, message: &str) -> ChatRequest {
    ChatRequest {
        message: Some(message.to_owned()),
        ..request(Op::Send, id)
    }
}

async fn run(chat: &dyn ChildChat, request: ChatRequest) -> Result<String, String> {
    chat.execute(request, Abort::new())
        .await
        .map_err(|error| error.message)
}

fn direct(first: &str, second: &str) -> ChatTarget {
    ChatTarget::Direct {
        ids: [first.to_owned(), second.to_owned()],
    }
}

fn post(tasks: &SubagentTasks, target: ChatTarget, text: &str) -> Result<Value, String> {
    let post = ChatPost {
        target,
        text: text.to_owned(),
        reply_to: None,
    };
    tasks.post(&post).map_err(|error| error.message)
}

/// Milo and Lumi, who may talk to each other, and Pip, who may not.
async fn team() -> (Fixture, [Arc<dyn ChildChat>; 3]) {
    let f = Fixture::new();
    for peers in [None, Some(true), Some(false)] {
        f.start_with("check", peers);
    }
    f.running(3).await;
    let mut chats: Vec<_> = f
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|request| request.chat.clone().unwrap())
        .collect();
    chats.sort_by_key(|chat| {
        ["Milo", "Lumi", "Pip"]
            .iter()
            .position(|n| *n == chat.participant().name)
    });
    let chats = chats.try_into().unwrap_or_else(|_| panic!("three chats"));
    (f, chats)
}

#[tokio::test]
async fn a_message_of_the_person_reaches_both_sides_or_the_whole_team() {
    let (f, [milo, lumi, pip]) = team().await;
    let (a, b) = (milo.participant().id, lumi.participant().id);
    let sent = post(&f.tasks, direct(&a, &b), "Human note").unwrap();
    assert_eq!(sent["state"], "queued");
    for (own, other) in [(&milo, &b), (&lumi, &a)] {
        let notice = own.inbox().notices();
        for part in [
            "New chat message",
            "Milo ↔ Lumi",
            "Direct dialogue",
            "User",
            "Human note",
        ] {
            assert!(notice.contains(part), "{part} is not in {notice}");
        }
        assert!(notice.contains(other.as_str()) && notice.contains(sent["id"].as_str().unwrap()));
        assert!(!own.inbox().pending());
    }
    assert!(!f.tasks.inbox().pending());
    post(&f.tasks, ChatTarget::Team {}, "Broadcast").unwrap();
    for inbox in [milo.inbox(), lumi.inbox(), f.tasks.inbox()] {
        assert!(inbox.notices().contains("All team members"));
    }
    assert!(!pip.inbox().pending());
    let c = pip.participant().id;
    assert_eq!(post(&f.tasks, direct(&a, &c), "x").unwrap_err(), DISABLED);
    assert_eq!(
        post(&f.tasks, direct(&a, &a), "x").unwrap_err(),
        "Unknown dialogue."
    );
    let journal: Vec<Event> = f
        .events
        .all()
        .into_iter()
        .map(|kind| Event::new("chat", kind))
        .collect();
    let again = SubagentTasks::for_session(f.events.sink(), &journal, "chat");
    assert!(!again.inbox().pending(), "old messages are not news");
    let history = again
        .communicate(request(Op::History, "team"), Abort::new())
        .await
        .unwrap();
    assert!(history.contains("Broadcast"));
}

#[tokio::test]
async fn a_reply_belongs_to_its_dialogue_and_history_pages_back() {
    let (_f, [milo, lumi, _]) = team().await;
    let sent = run(&*milo, text("Lumi", "Hello")).await.unwrap();
    let hello = serde_json::from_str::<Value>(&sent).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        run(&*lumi, request(Op::Receive, ""))
            .await
            .unwrap()
            .contains("Hello")
    );
    let reply_to = Some(hello.clone());
    let reply = ChatRequest {
        reply_to: reply_to.clone(),
        ..text("Milo", "Hi")
    };
    run(&*lumi, reply).await.unwrap();
    let last = ChatRequest {
        limit: Some(1),
        ..request(Op::History, "Lumi")
    };
    let last = run(&*milo, last).await.unwrap();
    assert!(last.contains("Reply to") && !last.contains("Hello"));
    let before = ChatRequest {
        before: reply_to.clone(),
        ..request(Op::History, "Lumi")
    };
    assert_eq!(run(&*milo, before).await.unwrap(), "No earlier messages.");
    let foreign = ChatRequest {
        reply_to,
        ..text("parent", "x")
    };
    let error = run(&*milo, foreign).await.unwrap_err();
    assert_eq!(error, "Reply target must belong to this dialogue.");
    assert_eq!(
        run(&*milo, text("Lumi", " ")).await.unwrap_err(),
        "Message required."
    );
    let error = run(&*milo, text("Milo", "me")).await.unwrap_err();
    assert_eq!(error, "Unknown contact. List available agents.");
}

#[tokio::test]
async fn without_peer_rights_only_the_parent_is_reachable() {
    let (f, [milo, lumi, pip]) = team().await;
    let contacts = run(&*milo, request(Op::List, "")).await.unwrap();
    assert!(contacts.contains("Lumi") && contacts.contains("Parent") && !contacts.contains("Pip"));
    run(&*lumi, text("Milo", "unread")).await.unwrap();
    assert!(f.tasks.allow_peers("Milo", false));
    assert!(
        !milo.inbox().pending(),
        "a peer message that waits is dropped"
    );
    assert!(!milo.inbox().peers_allowed());
    for (from, to) in [
        (&milo, "Lumi"),
        (&lumi, "Milo"),
        (&pip, "Lumi"),
        (&pip, "team"),
    ] {
        assert_eq!(run(&**from, text(to, "x")).await.unwrap_err(), DISABLED);
    }
    f.tasks
        .communicate(text("Milo", "still here"), Abort::new())
        .await
        .unwrap();
    let notice = milo.inbox().notices();
    assert!(notice.contains("Peer messaging: disabled") && notice.contains("still here"));
    f.tasks.allow_peers("Milo", true);
    run(&*milo, text("Lumi", "allowed")).await.unwrap();
}

#[tokio::test]
async fn a_paused_side_gets_its_messages_when_it_goes_on() {
    let (f, [milo, ..]) = team().await;
    f.tasks.pause("Milo", true);
    f.tasks
        .communicate(text("Milo", "new evidence"), Abort::new())
        .await
        .unwrap();
    let inbox = milo.inbox();
    assert!(inbox.paused() && inbox.pending() && inbox.notices().is_empty());
    let mut checkpoint = inbox.checkpoint(Abort::new());
    assert!(futures_util::poll!(&mut checkpoint).is_pending());
    f.tasks.pause("Milo", false);
    checkpoint.await.unwrap();
    assert!(inbox.notices().contains("new evidence"));
    f.tasks.pause("Milo", true);
    let signal = Abort::new();
    signal.cancel();
    assert!(
        inbox.checkpoint(signal).await.is_err(),
        "a stop ends the pause"
    );
}

#[tokio::test]
async fn a_mailbox_closes_only_when_nothing_waits_in_it() {
    let (f, [milo, lumi, _]) = team().await;
    run(&*lumi, text("Milo", "one more thing")).await.unwrap();
    let inbox = milo.inbox();
    assert!(!inbox.close_if_empty());
    assert!(inbox.notices().contains("one more thing"));
    assert!(inbox.close_if_empty());
    assert_eq!(f.tasks.get("Milo").unwrap().state.as_str(), "finishing");
    let late = f
        .tasks
        .communicate(text("Milo", "too late"), Abort::new())
        .await
        .unwrap_err();
    assert_eq!(late.message, "Recipient is no longer running.");
    assert_eq!(
        run(&*milo, text("Lumi", "x")).await.unwrap_err(),
        "This conversation has ended."
    );
    assert!(!f.tasks.pause("Milo", true));
}

#[tokio::test]
async fn a_model_gets_four_messages_at_a_time() {
    let (f, [milo, ..]) = team().await;
    for index in 0..5 {
        f.tasks
            .communicate(text("Milo", &format!("part {index}")), Abort::new())
            .await
            .unwrap();
    }
    let inbox: Arc<dyn Mailbox> = milo.inbox();
    let first = inbox.notices();
    assert!(first.contains("part 3") && !first.contains("part 4"));
    assert!(inbox.pending() && inbox.notices().contains("part 4"));
    let receive = ChatRequest {
        timeout_ms: Some(5),
        ..request(Op::Receive, "")
    };
    assert_eq!(run(&*milo, receive).await.unwrap(), "No new messages.");
}

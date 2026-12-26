//! Messages that come while the run is busy.

use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result};
use fl_events::EventKind;
use fl_ports::testing::FakeTool;
use fl_ports::{LoopStop, Mailbox, SteeringMessage};
use fl_proto::actor::Actor;
use serde_json::json;

use crate::support::{call, calls, chat, says};

/// Letters by the request they arrive before.
struct Letters {
    waiting: Mutex<Vec<String>>,
    closed: Mutex<bool>,
}

impl Mailbox for Letters {
    fn pending(&self) -> bool {
        !self.waiting.lock().unwrap().is_empty()
    }
    fn paused(&self) -> bool {
        false
    }
    fn peers_allowed(&self) -> bool {
        false
    }
    fn checkpoint(&self, _: Abort) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn notices(&self) -> String {
        std::mem::take(&mut *self.waiting.lock().unwrap()).join("\n")
    }
    fn close_if_empty(&self) -> bool {
        let is_empty = !self.pending();
        *self.closed.lock().unwrap() |= is_empty;
        is_empty
    }
}

#[tokio::test]
async fn a_letter_during_the_last_answer_gets_a_turn_before_the_report() {
    let letters = Arc::new(Letters {
        waiting: Mutex::default(),
        closed: Mutex::default(),
    });
    let turns = vec![
        says("<summary>First</summary>"),
        says("<summary>Second</summary>"),
    ];
    let mut chat = chat(turns, vec![]);
    chat.run.options.base.tool_context.child_inbox = Some(letters.clone());
    let emit = chat.run.options.base.emit.clone();
    let (post, is_sent) = (letters.clone(), Mutex::new(false));
    chat.run.options.base.emit = Arc::new(move |event| {
        if matches!(event, EventKind::MessageFinished(_))
            && !std::mem::replace(&mut *is_sent.lock().unwrap(), true)
        {
            post.waiting
                .lock()
                .unwrap()
                .push("Also check the logs".to_owned());
        }
        emit(event);
    });
    let result = chat.go().await.unwrap();
    assert_eq!(
        (result.stop_reason, result.summary.as_str()),
        (LoopStop::Done, "Second")
    );
    assert_eq!(chat.reasons(), ["steer", "done"]);
    let requests = chat.provider.requests();
    assert_eq!(
        requests[1].messages.last().unwrap().content(),
        "Also check the logs"
    );
    assert!(*letters.closed.lock().unwrap());
}

#[tokio::test]
async fn a_new_message_changes_what_the_reviewer_of_permissions_follows() {
    for (actor, expected) in [(None, None), (Some(Actor::Twin), Some("original words"))] {
        let sources = Arc::<Mutex<Vec<Option<String>>>>::default();
        let log = sources.clone();
        let mut look = FakeTool::new("look", "");
        look.answer = Arc::new(move |_, context| {
            let source = context.permission_intent.as_ref().and_then(|words| words());
            log.lock().unwrap().push(source);
            Box::pin(async { Ok(fl_events::ToolResult::ok("seen".to_owned())) })
        });
        let turns = vec![
            calls(vec![call("1", "look", json!({}))]),
            calls(vec![call("2", "look", json!({}))]),
            says("<summary>x</summary>"),
        ];
        let mut chat = chat(turns, vec![look]);
        chat.run.options.user_source = Some("original words".to_owned());
        let count = Mutex::new(0);
        chat.run.options.take_steering = Some(Arc::new(move || {
            let mut count = count.lock().unwrap();
            *count += 1;
            let messages = (*count == 2).then(|| SteeringMessage {
                text: "New words".to_owned(),
                actor,
                ..SteeringMessage::default()
            });
            Box::pin(async move { Ok(messages.into_iter().collect()) })
        }));
        chat.go().await.unwrap();
        let sources = sources.lock().unwrap();
        assert_eq!(sources[0].as_deref(), Some("original words"));
        assert_eq!(sources[1].as_deref(), expected);
    }
}

#[tokio::test]
async fn a_message_and_a_notice_are_recorded_as_what_they_are() {
    let mut chat = chat(vec![says("<summary>x</summary>")], vec![]);
    let messages = Mutex::new(vec![
        SteeringMessage {
            text: "typed <file>".to_owned(),
            display: Some("typed".to_owned()),
            queue_id: Some("q1".to_owned()),
            voice_share: Some(40.0),
            ..SteeringMessage::default()
        },
        SteeringMessage {
            text: "The job finished".to_owned(),
            notice: true,
            ..SteeringMessage::default()
        },
    ]);
    chat.run.options.take_steering = Some(Arc::new(move || {
        let messages = std::mem::take(&mut *messages.lock().unwrap());
        Box::pin(async { Ok(messages) })
    }));
    let result = chat.go().await.unwrap();
    let (typed, notice) = (&result.messages[1], &result.messages[2]);
    assert!(typed.content().starts_with("typed <file>"));
    assert!(typed.as_user().unwrap().sent_at.is_some());
    assert_eq!(notice.content(), "The job finished");
    let events = chat.events();
    let steer = events.iter().find_map(|event| match event {
        EventKind::SteerApplied(steer) => Some(steer),
        _ => None,
    });
    let steer = steer.unwrap();
    assert_eq!(
        (steer.text.as_str(), steer.input.as_deref()),
        ("typed", Some("typed <file>"))
    );
    assert_eq!(
        (steer.queue_id.as_deref(), steer.voice_share),
        (Some("q1"), Some(40))
    );
    assert!(events.iter().any(|event| matches!(event, EventKind::NoticeApplied(notice) if notice.text == "The job finished")));
}

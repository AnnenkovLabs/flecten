use fl_events::queue::{
    NewQueueItem, QueueItem, QueueItemMode, QueueItemState, RunQueue, SteeringController,
};
use serde_json::{Value, json};

fn add(queue: &mut RunQueue, text: &str) -> QueueItem {
    queue
        .add(NewQueueItem {
            text: text.into(),
            ..NewQueueItem::default()
        })
        .unwrap()
}

fn add_steer(queue: &mut RunQueue, text: &str, attachments: &[&str]) -> QueueItem {
    let attachments = Some(attachments.iter().map(|path| (*path).to_owned()).collect());
    let mode = Some(QueueItemMode::Steer);
    queue
        .add(NewQueueItem {
            text: text.into(),
            mode,
            attachments,
            ..NewQueueItem::default()
        })
        .unwrap()
}

fn ids(items: &[QueueItem]) -> Vec<&str> {
    items.iter().map(|item| item.id.as_str()).collect()
}

fn message<T>(result: fl_base::Result<T>) -> String {
    result.map(|_| ()).unwrap_err().to_string()
}

#[test]
fn pending_messages_are_added_edited_and_removed() {
    let mut queue = RunQueue::new();
    let first = add(&mut queue, "first");
    let second = add(&mut queue, "second");
    assert!(first.id.starts_with("q_") && first.id != second.id);
    let same = NewQueueItem {
        text: "other".into(),
        id: Some(first.id.clone()),
        ..NewQueueItem::default()
    };
    assert_eq!(queue.add(same).unwrap(), first);

    let edited = queue.edit(&first.id, "first edited").unwrap();
    assert_eq!(
        (edited.text.as_str(), edited.created_at),
        ("first edited", first.created_at)
    );
    assert_eq!(queue.remove(&second.id).unwrap().id, second.id);
    assert_eq!(ids(queue.list()), [&first.id]);
    assert_eq!(
        message(queue.edit(&second.id, "gone")),
        format!("queue item not found: {}", second.id)
    );
    assert!(queue.edit(&first.id, "").is_err());
    assert_eq!(queue.list()[0].text, "first edited");
}

#[test]
fn an_empty_list_of_attachments_is_no_attachment() {
    let mut queue = RunQueue::new();
    let new = NewQueueItem {
        text: "x".into(),
        attachments: Some(Vec::new()),
        ..NewQueueItem::default()
    };
    assert_eq!(queue.add(new).unwrap().attachments, None);
}

#[test]
fn a_message_on_its_way_cannot_be_changed() {
    let mut queue = RunQueue::new();
    let item = add(&mut queue, "busy");
    queue.take_by_id(&item.id).unwrap();
    let error = |action: &str, state: &str| {
        format!("cannot {action} queue item {} in state {state}", item.id)
    };
    assert_eq!(
        message(queue.edit(&item.id, "late")),
        error("edit", "sending")
    );
    assert_eq!(message(queue.remove(&item.id)), error("remove", "sending"));
    assert_eq!(
        message(queue.take_by_id(&item.id)),
        error("send", "sending")
    );
    queue.mark_cancelled(&item.id).unwrap();
    assert_eq!(
        message(queue.mark_sent(&item.id)),
        error("mark sent", "cancelled")
    );
}

#[test]
fn queued_messages_are_taken_once_and_steering_stays() {
    let mut queue = RunQueue::new();
    let steer = add_steer(&mut queue, "now", &[]);
    let first = add(&mut queue, "one");
    let second = add(&mut queue, "two");
    let mode = Some(QueueItemMode::Queue);
    let taken = queue.take_next(mode).unwrap();
    assert_eq!(
        (taken.id, taken.state),
        (first.id.clone(), QueueItemState::Sending)
    );
    assert_eq!(queue.take_next(mode).unwrap().id, second.id);
    assert_eq!(queue.take_next(mode), None);
    assert_eq!(
        queue.mark_sent(&first.id).unwrap().state,
        QueueItemState::Sent
    );
    assert_eq!(queue.take_next(None).unwrap().id, steer.id);
}

#[test]
fn promoted_messages_go_first_until_the_run_stops() {
    let mut queue = RunQueue::new();
    let [first, second, third] = ["first", "second", "third"].map(|text| add(&mut queue, text).id);
    let promoted = queue.promote(&second, Some(1000)).unwrap();
    assert_eq!(
        (promoted.mode, promoted.dispatched_at),
        (QueueItemMode::Steer, Some(1000))
    );
    assert_eq!(ids(queue.list()), [&second, &first, &third]);
    assert_eq!(
        queue.promote(&second, Some(2000)).unwrap().dispatched_at,
        Some(1000)
    );
    assert!(message(queue.edit(&second, "too late")).ends_with("in state sending"));
    assert!(message(queue.remove(&second)).ends_with("in state sending"));
    queue.promote(&third, Some(1500)).unwrap();
    assert_eq!(ids(queue.list()), [&second, &third, &first]);
    assert!(queue.clear_dispatched());
    assert!(!queue.clear_dispatched());
    assert_eq!(
        queue.edit(&second, "edited after stop").unwrap().text,
        "edited after stop"
    );
    assert_eq!(
        queue.take_by_id(&third).unwrap().state,
        QueueItemState::Sending
    );
}

#[test]
fn a_queue_survives_a_restart_without_sending_twice() {
    let mut queue = RunQueue::new();
    let sent = add(&mut queue, "sent");
    queue.take_by_id(&sent.id).unwrap();
    queue.mark_sent(&sent.id).unwrap();
    let pending = add(&mut queue, "pending");
    let sending = add(&mut queue, "sending");
    queue.take_by_id(&sending.id).unwrap();
    add_steer(&mut queue, "steer", &["/tmp/a.txt"]);

    let saved = serde_json::to_value(queue.serialize()).unwrap();
    let keys: Vec<&String> = saved["items"][2].as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        ["id", "text", "mode", "createdAt", "attachments", "state"]
    );
    let mut restored = RunQueue::restore(saved).unwrap();
    assert_eq!(restored.list(), &queue.list()[1..]);
    assert_eq!(
        restored.take_next(Some(QueueItemMode::Queue)).unwrap().id,
        pending.id
    );
    assert_eq!(restored.take_next(Some(QueueItemMode::Queue)), None);
}

#[test]
fn a_damaged_queue_is_refused() {
    let item =
        json!({ "id": "q", "text": "x", "mode": "queue", "createdAt": 1, "state": "pending" });
    let restore = |version: u32, items: Value| {
        RunQueue::restore(json!({ "version": version, "items": items }))
    };
    assert!(restore(1, json!([item])).is_ok());
    assert!(restore(2, json!([])).is_err());
    assert!(restore(1, json!([{ "id": "q_1" }])).is_err());
    assert_eq!(
        message(restore(1, json!([item, item]))),
        "queue item ids must be unique"
    );
}

fn steer(id: &str) -> QueueItem {
    let item = json!({ "id": id, "text": "steer now", "mode": "steer", "createdAt": 1, "state": "pending" });
    serde_json::from_value(item).unwrap()
}

#[test]
fn a_message_steers_once() {
    let mut steering = SteeringController::new();
    let item = steer("q_steer");
    assert!(steering.push(&item));
    assert!(!steering.push(&item));
    assert!(steering.push(&steer("q_other")));
    assert!(!steering.push(&QueueItem {
        mode: QueueItemMode::Queue,
        ..steer("q_queue")
    }));
    assert!(!steering.push(&QueueItem {
        state: QueueItemState::Sent,
        ..steer("q_sent")
    }));
    assert_eq!(steering.take_at_boundary().len(), 2);
    assert!(!steering.push(&item) && !steering.has_pending());
    steering.clear();
    assert!(steering.push(&item));
}

#[test]
fn a_waiting_message_follows_edits_and_cancellation() {
    let mut steering = SteeringController::new();
    let item = steer("q_steer");
    steering.push(&item);
    assert!(!steering.push(&QueueItem {
        text: "edited".into(),
        ..item
    }));
    assert_eq!(steering.take_at_boundary()[0].text, "edited");
    steering.push(&steer("q_cancel"));
    assert!(!steering.push(&QueueItem {
        state: QueueItemState::Cancelled,
        ..steer("q_cancel")
    }));
    assert!(!steering.has_pending());
}

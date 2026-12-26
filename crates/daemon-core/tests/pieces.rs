use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use fl_daemon_core::{
    CommandIssue, EventRing, ProblemCode, RestartPolicy, RingLimits, command_timeout, refuse, wire,
    wire_command,
};
use fl_ports::SANDBOX_WAIT;
use serde_json::{Value, json};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

fn issue(command: Value) -> Option<(String, Option<String>)> {
    wire_command(command).err().map(
        |CommandIssue {
             message,
             request_id,
         }| (message, request_id),
    )
}

#[test]
fn a_command_needs_an_object_a_known_type_and_a_string_request_id() {
    assert!(wire_command(json!({ "type": "run", "requestId": "r1", "text": "hi" })).is_ok());
    for (command, message, id) in [
        (json!("status"), "command must be an object", None),
        (
            json!({ "type": "status", "requestId": 1 }),
            "requestId must be a string",
            None,
        ),
        (
            json!({ "requestId": "r1" }),
            "command type is required",
            Some("r1"),
        ),
        (
            json!({ "type": "", "requestId": "r1" }),
            "command type is required",
            Some("r1"),
        ),
        (
            json!({ "type": "nope", "requestId": "r2" }),
            "unknown command: nope",
            Some("r2"),
        ),
        (
            json!({ "type": "lines.event" }),
            "lines.event is for the daemon only",
            None,
        ),
    ] {
        assert_eq!(
            issue(command),
            Some((message.to_owned(), id.map(str::to_owned)))
        );
    }
}

#[test]
fn a_command_that_waits_for_a_sandbox_a_push_or_a_checkout_gets_the_time_for_it() {
    let minute = Duration::from_secs(60);
    let minutes = |kind| command_timeout(kind, minute).as_secs() / 60;
    for kind in [
        "chat.move.land",
        "chat.move.landed",
        "sandboxes.apply",
        "sandboxes.create",
        "sandboxes.enter",
    ] {
        assert_eq!(command_timeout(kind, minute), SANDBOX_WAIT + minute);
    }
    let named = [
        "computers.pair",
        "computers.ssh",
        "computers.move",
        "chat.move.pack",
        "git.run",
        "pulls.checkout",
    ];
    assert_eq!(named.map(minutes), [1, 10, 3, 11, 19, 44]);
    assert_eq!(minutes("status"), 1);
}

fn ring(max_entries: usize, max_chars: usize, floor: u64) -> EventRing {
    EventRing::new(
        Arc::new(AtomicU64::new(floor)),
        RingLimits {
            max_entries,
            max_chars,
        },
    )
}

fn lines(ring: &EventRing, after: u64, client: Option<&str>) -> Option<Vec<String>> {
    Some(
        ring.after(after, client)?
            .iter()
            .map(|entry| entry.line.to_string())
            .collect(),
    )
}

#[test]
fn the_ring_replays_what_it_covers_and_never_with_a_hole() {
    let mut events = ring(3, 1_000, 40);
    assert_eq!((events.head(), lines(&events, 39, None)), (40, None));
    assert_eq!(lines(&events, 40, None), Some(vec![]));
    for line in ["a", "b", "c", "d", "e"] {
        events.append(line, None);
    }
    assert_eq!(events.head(), 45);
    assert_eq!(lines(&events, 41, None), None);
    assert_eq!(lines(&events, 42, None).unwrap(), ["c", "d", "e"]);
    assert_eq!(lines(&events, 45, None), Some(vec![]));
    assert_eq!(lines(&events, 46, None), None);

    // By size too, in the units of the clients: every letter here is two bytes.
    let mut events = ring(100, 10, 0);
    for line in ["абвгд", "ежзик", "лмн"] {
        events.append(line, None);
    }
    assert_eq!(lines(&events, 0, None), None);
    assert_eq!(lines(&events, 1, None).unwrap(), ["ежзик", "лмн"]);
}

#[test]
fn the_ring_shows_a_reply_only_to_the_client_it_belongs_to() {
    let mut events = ring(10, 1_000, 0);
    events.append("event", None);
    events.append("reply", Some("client-a"));
    assert_eq!(
        lines(&events, 0, Some("client-a")).unwrap(),
        ["event", "reply"]
    );
    assert_eq!(lines(&events, 0, Some("client-b")).unwrap(), ["event"]);
    assert_eq!(lines(&events, 0, None).unwrap(), ["event"]);
}

#[test]
fn messages_of_the_daemon_keep_secrets_out_and_the_lines_of_a_runtime_as_they_are() {
    let line = r#"{"b":1.0,"a":"\u00e9"}"#;
    assert_eq!(
        wire::message_frame(7, line),
        format!(r#"{{"cursor":7,"message":{line}}}"#)
    );
    assert_eq!(
        wire::sse_message("e", 7, line),
        format!("id: e-7\nevent: message\ndata: {line}\n\n")
    );
    let secret = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
    for message in [
        wire::failed_response("r", secret),
        wire::agent_exit(None, None, Some(secret)),
        wire::computer_folder(secret),
    ] {
        assert!(!wire::line(message).contains(secret));
    }
    assert_eq!(
        wire::line(wire::agent_exit(Some(3), None, None)),
        r#"{"type":"agent.exit","code":3}"#
    );
    assert_eq!(
        refuse(404, ProblemCode::NotFound, "x").code.as_str(),
        "not_found"
    );
}

#[tokio::test(start_paused = true)]
async fn restarts_wait_longer_after_each_failure_until_the_attempts_are_used_up() {
    let (ran, mut runs) = mpsc::unbounded_channel();
    let mut policy = RestartPolicy::new(Handle::current());
    for expected in [1, 2, 4, 8, 15] {
        let (ran, planned) = (ran.clone(), tokio::time::Instant::now());
        assert!(policy.schedule(Box::new(move || {
            ran.send(planned.elapsed().as_secs()).unwrap()
        })));
        assert!(policy.is_pending());
        // A single status does not reset the budget: the process has to stay up.
        policy.recovered();
        assert_eq!(runs.recv().await, Some(expected));
        assert!(!policy.is_pending());
    }
    assert!(!policy.schedule(Box::new(|| panic!("no attempts are left"))));
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_restart_never_runs() {
    let mut policy = RestartPolicy::new(Handle::current());
    policy.schedule(Box::new(|| panic!("it was cancelled")));
    policy.cancel();
    assert!(!policy.is_pending());
    tokio::time::sleep(Duration::from_secs(60)).await;
}

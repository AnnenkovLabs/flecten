use std::sync::{Arc, Mutex};

use fl_events::RunStopReason;
use fl_orchestration::{CapEngine, LedCaps, chat_commands};
use fl_ports::testing::{ScriptedProvider, session_options};
use fl_ports::{CommandInput, LedChats};
use serde_json::{Value, json};

use crate::handed::Handed;
use crate::pair::{links, no_engine, pair, start};
use crate::support::{config, lock, signal, until};

const PACKAGE: &str = "0123456789abcdef";

#[tokio::test]
async fn a_chat_starts_on_the_code_as_it_is_here_and_apply_brings_its_work_back() {
    let pair = pair().await;
    let listed = pair.run(json!({ "operation": "computers" })).await.output;
    let there = pair.root.join("there");
    assert!(listed.starts_with("# Computers (2)\n- this computer (`Here`): online, cores free: 4"));
    let line = format!(
        "- `Desk` (id: c_there): online, cores free: 7.5, agents at work: 0, this project: {}, models: 1",
        there.display()
    );
    assert!(listed.contains(&line), "{listed}");

    let (id, result) = pair.start().await;
    assert!(
        result.output.contains("uncommitted work included"),
        "{}",
        result.output
    );
    assert!(
        result
            .output
            .contains("It works in its own sandbox on branch flecten/")
    );
    assert_eq!(
        *lock(&pair.done),
        ["pack here whole, known 1", "keep", "land"]
    );
    let (chat, run) = pair.there.runs().remove(0);
    assert_eq!(
        (chat.as_str(), run.orchestrator.as_deref()),
        (id.as_str(), Some("lead"))
    );
    assert_eq!(
        links(&there)[0]["away"]["computer"],
        fl_base::env::host_name()
    );

    let read = pair.run(json!({ "operation": "read", "id": id })).await;
    assert!(
        read.output.contains("This chat runs on `Desk` in "),
        "{}",
        read.output
    );
    let early = pair.run(json!({ "operation": "apply", "id": id })).await;
    assert!(
        early
            .error
            .unwrap()
            .contains("Only a finished chat can be applied")
    );
    pair.there.finish(&id, RunStopReason::Done, "Copied.");
    until("the end to be noted", || {
        links(&there)[0]["state"] == "finished"
    })
    .await;
    lock(&pair.done).clear();
    let applied = pair.run(json!({ "operation": "apply", "id": id })).await;
    assert!(
        applied
            .output
            .starts_with("Applied 1 file(s) of the chat on Desk to "),
        "{applied:?}"
    );
    let done = lock(&pair.done).clone();
    assert!(done[0].ends_with("on its base, known 0") && done[1] == "apply to here against a");
    assert!(
        pair.run(json!({ "operation": "list" }))
            .await
            .output
            .contains("## On other computers")
    );
}

#[tokio::test]
async fn an_aborted_start_leaves_nothing_on_either_side() {
    for step in [
        "computers",
        "record",
        "chat.move.known",
        "transfer",
        "code.land",
        "chats.led",
    ] {
        let pair = pair().await;
        let run = signal();
        *lock(&pair.link.abort) = Some((step.to_owned(), run.clone()));
        let result = pair
            .lead
            .execute("lead", start(json!({ "computer": "Desk" })), run)
            .await;
        assert!(!result.ok, "{step}: {result:?}");
        assert!(lock(&pair.link.entries).is_empty(), "{step}");
        assert_eq!(pair.made(), 0, "{step}");
        let chats = lock(&pair.there.0.chats).len();
        assert_eq!(chats, 0, "{step}");
    }
}

#[tokio::test]
async fn a_computer_that_is_away_gets_nothing_and_hears_a_stop_later() {
    let pair = pair().await;
    let (id, _) = pair.start().await;
    lock(&pair.link.computer)["online"] = false.into();
    let send = json!({ "operation": "send", "id": id, "message": "more" });
    let error = pair.run(send).await.error.unwrap();
    let expected =
        format!("Desk is offline. Last known state of chat {id}: working. Nothing was sent.");
    assert_eq!(error, expected);
    let list = pair.run(json!({ "operation": "list" })).await.output;
    assert!(list.contains("computer: `Desk` (offline)"), "{list}");
    let stop = pair.run(json!({ "operation": "stop", "id": id })).await;
    assert!(stop.output.contains("is stopped when it returns"));
    let error = pair
        .lead
        .execute("lead", start(json!({ "computer": "Desk" })), signal())
        .await
        .error;
    assert_eq!(error.unwrap(), "Desk is offline. Nothing was started.");
    // A stopped leader stops its chats there too.
    pair.lead.stop_led("lead").await.unwrap();
    let last = lock(&pair.link.asked).last().unwrap().clone();
    assert_eq!(last, json!({ "op": "end", "chats": [id], "drop": false }));
}

#[tokio::test]
async fn a_start_elsewhere_names_what_is_wrong() {
    let pair = pair().await;
    let error = async |extra: Value| {
        pair.lead
            .execute("lead", start(extra), signal())
            .await
            .error
            .unwrap()
    };
    let unknown = error(json!({ "computer": "Laptop" })).await;
    assert_eq!(
        unknown,
        "There is no computer Laptop. Added: Desk (id: c_there)."
    );
    let model = error(json!({ "computer": "Desk", "model": "other/lead" })).await;
    assert_eq!(
        model,
        "other/lead is not connected on Desk. Connected there: test/led."
    );
    let folder = error(json!({ "computer": "Desk", "folder": "/nowhere" })).await;
    assert!(
        folder.starts_with("/nowhere is not a folder of Desk. Its folders: "),
        "{folder}"
    );
    lock(&pair.link.computer)["projects"][0]["trusted"] = false.into();
    let trust = error(json!({ "computer": "Desk" })).await;
    assert!(
        trust.contains("is not trusted on Desk. Trust it there"),
        "{trust}"
    );
    assert!(pair.there.runs().is_empty());
}

fn command(value: Value) -> CommandInput {
    CommandInput::parse(value).unwrap()
}

#[tokio::test]
async fn news_are_told_until_they_are_heard() {
    let pair = pair().await;
    let (id, _) = pair.start().await;
    let ask = || {
        pair.link.there.call(command(
            json!({ "type": "chats.led.news", "leader": "lead" }),
        ))
    };
    let quiet = ask().await.unwrap().unwrap()["news"].take();
    assert_eq!(quiet["prompt"], Value::Null);
    assert_eq!(
        quiet["states"],
        json!([{ "chat": id, "state": "working", "sandbox": true }])
    );
    pair.there
        .finish(&id, RunStopReason::Done, "Finished the long task.");
    let there = pair.root.join("there");
    until("the end to be noted", || {
        links(&there)[0]["state"] == "finished"
    })
    .await;
    // The leader is not here, so nothing wakes it here.
    assert_eq!(pair.there.runs().len(), 1);
    let news = ask().await.unwrap().unwrap()["news"].take();
    assert!(
        news["prompt"]
            .as_str()
            .unwrap()
            .contains("Finished the long task.")
    );
    let again = ask().await.unwrap().unwrap()["news"].take();
    assert_eq!(again["chats"], news["chats"]);

    let wake =
        json!({ "type": "chats.wake", "sessionId": "lead", "prompt": news["prompt"], "id": "n_1" });
    let table = chat_commands(Some(pair.lead.clone()));
    for _ in 0..2 {
        let woken = table.call(command(wake.clone())).await.unwrap().unwrap();
        assert_eq!(woken["accepted"], true);
    }
    assert_eq!(pair.here.runs().len(), 1, "the same news wakes a chat once");
    let heard = json!({ "type": "chats.led.heard", "leader": "lead", "chats": news["chats"] });
    pair.link.there.call(command(heard)).await.unwrap();
    assert_eq!(ask().await.unwrap().unwrap()["news"]["prompt"], Value::Null);
}

#[tokio::test]
async fn a_leader_elsewhere_reaches_only_its_own_chats() {
    let pair = pair().await;
    let (id, _) = pair.start().await;
    pair.there.chat("own", "Mine.");
    let send = async |leader: &str, args: Value| {
        let command = command(json!({
            "type": "chats.led", "args": args,
            "leader": { "id": leader, "title": "Foreign", "computer": "Elsewhere" },
        }));
        match pair.link.there.call(command).await {
            Ok(reply) => {
                let result = reply.unwrap()["result"].take();
                assert_eq!(result["ok"], false);
                result["output"].as_str().unwrap().to_owned()
            }
            Err(error) => error.message,
        }
    };
    let own = send(
        "lead",
        json!({ "operation": "send", "id": "own", "message": "x" }),
    )
    .await;
    assert_eq!(
        own,
        "You can write only to chats you started on that computer."
    );
    let stop = send("other", json!({ "operation": "stop", "id": id })).await;
    assert_eq!(stop, format!("This chat does not lead {id}."));
    let nested = send("lead", json!({ "operation": "computers" })).await;
    assert_eq!(
        nested,
        "This is not something a chat does on another computer."
    );
    // The led chat itself cannot go on to a third computer.
    let onward = pair
        .led
        .execute(&id, start(json!({ "computer": "Third" })), signal())
        .await;
    assert!(
        onward
            .error
            .unwrap()
            .contains("stays on the computer it runs on")
    );

    let bad = json!({ "type": "code.pack", "id": "../x", "chat": id, "leader": "lead" });
    assert!(pair.link.there.call(command(bad)).await.is_err());
    let pack = json!({ "type": "code.pack", "id": format!("mv_{PACKAGE}"), "chat": id, "leader": "other" });
    let refused = pair.link.there.call(command(pack)).await.unwrap_err();
    assert_eq!(refused.message, format!("This chat does not lead {id}."));
    let absent =
        chat_commands(None).call(command(json!({ "type": "chats.led.news", "leader": "x" })));
    assert_eq!(
        absent.await.unwrap_err().message,
        "Chats are unavailable in this folder."
    );
}

#[tokio::test]
async fn a_chat_there_is_never_freer_than_its_leader() {
    let pair = pair().await;
    let (id, _) = pair.start().await;
    let there = pair.root.join("there");
    // After a restart the cap comes back from the file.
    let made: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = Arc::clone(&made);
    let engine: CapEngine = Arc::new(move |rules, destructive| {
        lock(&seen).push(json!({ "rules": rules, "destructive": destructive }));
        Arc::new(Handed)
    });
    let caps = LedCaps::load(&there, engine).await.unwrap();
    let mut settings = (*config(&there)).clone();
    settings.sandbox.enabled = false;
    settings.sandbox.allow_network = true;
    let settings = Arc::new(settings);
    let capped = caps.config(Arc::clone(&settings), Some(&id));
    let lead = config(&there);
    assert_eq!(capped.sandbox.enabled, lead.sandbox.enabled);
    assert_eq!(capped.sandbox.allow_network, lead.sandbox.allow_network);
    assert!(Arc::ptr_eq(
        &caps.config(Arc::clone(&settings), Some("own")),
        &settings
    ));

    let provider = ScriptedProvider::new(Vec::new());
    let mut options = session_options(&there, provider, Arc::new(Handed));
    caps.apply(&settings, "own", &mut options);
    assert!(options.permissions.is_none());
    for _ in 0..2 {
        caps.apply(&settings, &id, &mut options);
    }
    assert!(options.permissions.is_some() && options.security.is_some());
    let made = lock(&made).clone();
    assert_eq!(made.len(), 1, "one engine for a chat");
    assert!(!made[0]["rules"].as_array().unwrap().is_empty());
    let none = LedCaps::load(&pair.root, no_engine()).await.unwrap();
    assert!(Arc::ptr_eq(
        &none.config(Arc::clone(&settings), Some(&id)),
        &settings
    ));
}

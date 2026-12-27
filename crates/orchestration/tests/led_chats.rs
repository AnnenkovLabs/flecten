use fl_base::Error;
use fl_base::testing::TempDir;
use fl_events::storage::SessionSummary;
use fl_events::{Command, EventKind, RunStopReason, ToolResult};
use fl_orchestration::ChatService;
use fl_ports::SessionPeek;
use fl_ports::{LedChats, codes};
use fl_proto::actor::Actor;
use serde_json::{Value, json};

use crate::pair::{args, deps, links, start};
use crate::support::{Fake, Play, config, folder, git, lock, repository, signal, summary, until};

struct Setup {
    cwd: TempDir,
    fake: Fake,
    chats: ChatService,
}

/// A folder with the chat `lead`, whose run goes on.
async fn setup() -> Setup {
    let cwd = folder();
    let config = config(&cwd.join("sandboxes"));
    let project = cwd.join("project");
    repository(&project, &[("README.md", "hello\n")]);
    let fake = Fake::new(&project, std::sync::Arc::clone(&config));
    fake.chat("lead", "Delegate it.");
    lock(&fake.0.busy).insert("lead".to_owned());
    let chats = ChatService::new(deps(&project, &fake, config).await);
    Setup { cwd, fake, chats }
}

impl Setup {
    async fn run(&self, value: Value) -> ToolResult {
        self.chats.execute("lead", args(value), signal()).await
    }

    async fn start(&self, extra: Value) -> String {
        let result = self.chats.execute("lead", start(extra), signal()).await;
        assert!(result.ok, "{:?}", result.error);
        result.data.unwrap()["sessionId"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// The prompts that woke the leader.
    fn wakes(&self) -> Vec<String> {
        let runs = self.fake.runs().into_iter();
        runs.filter(|(chat, _)| chat == "lead")
            .map(|(_, run)| run.prompt)
            .collect()
    }

    fn links(&self) -> Value {
        links(&self.cwd.join("project"))
    }

    fn free_leader(&self) {
        self.fake.finish("lead", RunStopReason::Done, "Waiting.");
    }
}

#[tokio::test]
async fn a_led_chat_gets_the_brief_and_wakes_its_leader_with_the_report() {
    let setup = setup().await;
    let result = setup
        .chats
        .execute("lead", start(json!({})), signal())
        .await;
    assert!(
        result
            .output
            .contains("It works in the same folder as you."),
        "{}",
        result.output
    );
    let id = result.data.unwrap()["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let (chat, run) = setup.fake.runs().remove(0);
    assert_eq!((chat, run.prompt.as_str()), (id.clone(), "Write made.txt."));
    assert_eq!(
        (run.actor, run.orchestrator.as_deref()),
        (Some(Actor::Agent), Some("lead"))
    );
    assert_eq!(run.started_by.unwrap().model, "test/led");
    let origin = &run.contexts.unwrap()[0];
    assert_eq!(
        (origin.source.as_str(), origin.label.as_str()),
        ("lead", "Chat lead")
    );
    assert!(origin.text.contains("written by the agent of another chat"));
    assert_eq!(
        *lock(&setup.fake.0.renamed),
        [(id.clone(), "Second opinion".to_owned())]
    );
    assert_eq!(lock(&setup.fake.0.direct)[0], id);

    // It leads no chats of its own.
    let nested = setup.chats.execute(&id, start(json!({})), signal()).await;
    assert!(nested.error.unwrap().contains("leads no chats of its own"));

    setup
        .fake
        .finish(&id, RunStopReason::Done, "Child report: all done.");
    // A busy leader hears of it when its own run is over.
    until("the end to be noted", || {
        setup.links()[0]["state"] == "finished"
    })
    .await;
    assert!(setup.wakes().is_empty());
    setup.free_leader();
    until("the leader to be woken", || setup.wakes().len() == 1).await;
    let wake = setup.wakes().remove(0);
    assert!(wake.contains("Child report: all done."), "{wake}");
    assert!(wake.contains("- state: finished"));
    until("the delivery to be noted", || {
        setup.links()[0]["delivered"] == true
    })
    .await;
}

#[tokio::test]
async fn a_server_left_running_does_not_hold_back_the_report() {
    let setup = setup().await;
    let id = setup.start(json!({})).await;
    setup.free_leader();
    let peek = SessionPeek {
        jobs: 1,
        ..SessionPeek::default()
    };
    lock(&setup.fake.0.peeks).insert(id.clone(), peek);
    setup.fake.finish(&id, RunStopReason::Done, "It serves.");
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert!(setup.links()[0]["state"] == "working" && setup.wakes().is_empty());
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(5 * 60)).await;
    tokio::time::resume();
    until("the leader to be woken", || setup.wakes().len() == 1).await;
    assert!(setup.wakes()[0].contains("It serves."));
}

#[tokio::test]
async fn a_question_wakes_the_leader_once_and_its_answer_reaches_the_chat() {
    let setup = setup().await;
    let id = setup.start(json!({})).await;
    setup.free_leader();
    let question = serde_json::from_value(json!({
        "id": "q_1", "createdAt": 1, "questions": [{
            "id": "c", "header": "Colour", "question": "Which colour?", "multiple": false,
            "allowCustom": true, "options": [{ "label": "Red" }, { "label": "Blue" }],
        }],
    }));
    setup.fake.emit(
        &id,
        EventKind::QuestionRequested {
            question: question.unwrap(),
        },
    );
    until("the question to be told", || setup.wakes().len() == 1).await;
    assert!(
        setup.wakes()[0].contains("Which colour?") && setup.wakes()[0].contains("questionId: q_1")
    );
    let read = setup.run(json!({ "operation": "read", "id": id })).await;
    assert!(read.output.contains("Which colour?") && read.output.contains("- state: asking"));
    let answers = json!([{ "id": "c", "values": [], "customText": "green" }]);
    let none = json!({ "operation": "answer", "id": id, "questionId": "q_9", "answers": answers });
    assert!(
        setup
            .run(none)
            .await
            .error
            .unwrap()
            .contains("has no open question q_9")
    );
    let answer =
        json!({ "operation": "answer", "id": id, "questionId": "q_1", "answers": answers });
    assert!(setup.run(answer).await.ok);
    let sent = lock(&setup.fake.0.sent);
    let answered = sent.iter().any(|routed| {
        matches!(&routed.command, Command::QuestionRespond { id, orchestrator, .. }
            if id == "q_1" && orchestrator.as_deref() == Some("lead"))
    });
    assert!(answered);
}

#[tokio::test]
async fn stopping_the_leader_stops_its_chats_and_nothing_wakes_it() {
    let setup = setup().await;
    let id = setup.start(json!({})).await;
    setup.free_leader();
    setup.chats.stop_led("lead").await.unwrap();
    assert!(!lock(&setup.fake.0.busy).contains(&id));
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(setup.wakes().is_empty());
    let link = setup.links()[0].take();
    assert!(
        link["state"] == "stopped" && link["delivered"] == true,
        "{link}"
    );
}

#[tokio::test]
async fn a_chat_the_user_stopped_waits_for_the_user() {
    let setup = setup().await;
    let id = setup.start(json!({})).await;
    setup.fake.finish(&id, RunStopReason::Stopped, "");
    until("stopped", || setup.links()[0]["state"] == "stopped").await;
    let again = json!({ "operation": "send", "id": id, "message": "Go on." });
    let refused = setup.run(again.clone()).await;
    assert!(refused.error.unwrap().contains("The user stopped"));

    // A chat nobody leads says so itself, to `read` as well as to `send`.
    setup.fake.chat("own", "Mine.");
    for chat in lock(&setup.fake.0.chats).iter_mut() {
        if chat.id == "own" {
            chat.stop_reason = Some(RunStopReason::Stopped);
            chat.updated_at = fl_base::time::iso(fl_base::time::now_ms());
        }
    }
    let read = setup.run(json!({ "operation": "read", "id": "own" })).await;
    assert!(read.output.contains("state: stopped"), "{}", read.output);
    let held = setup
        .run(json!({ "operation": "send", "id": "own", "message": "Go on." }))
        .await;
    assert!(held.error.unwrap().contains("The user stopped"));

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    setup.fake.chat("lead", "Let it go on.");
    let sent = setup.run(again).await;
    assert!(sent.ok, "{:?}", sent.error);
}

#[tokio::test]
async fn the_work_of_a_sandboxed_chat_reaches_the_project_when_the_leader_applies_it() {
    let setup = setup().await;
    let project = setup.cwd.join("project");
    let id = setup.start(json!({ "sandbox": true })).await;
    let sandbox = std::fs::read_dir(setup.cwd.join("sandboxes"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    std::fs::write(sandbox.path().join("made.txt"), "made\n").unwrap();
    let apply = json!({ "operation": "apply", "id": id });
    let early = setup.run(apply.clone()).await;
    assert_eq!(
        early.error.unwrap(),
        "Only a finished chat can be applied. State: working."
    );
    setup.free_leader();
    setup.fake.finish(&id, RunStopReason::Done, "Child report.");
    until("the leader to be woken", || setup.wakes().len() == 1).await;
    assert!(
        setup.wakes()[0].contains("- changed files: `made.txt`"),
        "{}",
        setup.wakes()[0]
    );
    let applied = setup.run(apply).await;
    assert!(
        applied
            .output
            .starts_with("Applied 1 file(s) of branch flecten/"),
        "{applied:?}"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("made.txt")).unwrap(),
        "made\n"
    );
}

#[tokio::test]
async fn nothing_stays_of_a_chat_that_could_not_start() {
    let setup = setup().await;
    let refused = Error::new(codes::TASK_LIMIT, "Too many chats work.");
    *lock(&setup.fake.0.play) = Play::Refused(refused);
    let result = setup
        .chats
        .execute("lead", start(json!({ "sandbox": true })), signal())
        .await;
    let error = "Too many chats work. The chat can be started when another one finishes.";
    assert_eq!(result.error.as_deref(), Some(error));
    assert_eq!(setup.links(), json!([]));
    assert_eq!(
        std::fs::read_dir(setup.cwd.join("sandboxes"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(
        git(
            &setup.cwd.join("project"),
            &["branch", "--list", "flecten/*"]
        ),
        ""
    );
}

#[tokio::test]
async fn a_model_and_its_reasoning_are_checked_before_anything_starts() {
    let setup = setup().await;
    let unknown = setup
        .chats
        .execute("lead", start(json!({ "model": "led" })), signal())
        .await;
    assert!(unknown.error.unwrap().contains("provider/model"));
    let effort = start(json!({ "reasoning": "max" }));
    let error = setup
        .chats
        .execute("lead", effort, signal())
        .await
        .error
        .unwrap();
    assert_eq!(
        error,
        "reasoning max is not supported by test/led. Valid levels: low, high."
    );
    assert!(setup.fake.runs().is_empty());
}

#[tokio::test]
async fn a_leader_writes_to_working_and_idle_chats_but_not_to_others() {
    let setup = setup().await;
    let send = |id: &str| json!({ "operation": "send", "id": id, "message": "More." });
    let id = setup.start(json!({})).await;
    let busy = setup.run(send(&id)).await;
    assert!(busy.output.contains("reads it at its next step"));
    assert!(
        matches!(&lock(&setup.fake.0.sent).last().unwrap().command, Command::QueueAdd(add)
        if add.text == "More." && add.contexts.is_none())
    );
    // A chat the user started learns who writes to it.
    setup.fake.chat("own", "Mine.");
    assert!(
        setup
            .run(send("own"))
            .await
            .output
            .contains("started again")
    );
    let (_, run) = setup.fake.runs().pop().unwrap();
    assert_eq!(run.contexts.unwrap()[0].source, "lead");
    assert!(
        setup
            .run(send("lead"))
            .await
            .error
            .unwrap()
            .contains("itself")
    );
    assert!(
        setup
            .run(send("nobody"))
            .await
            .error
            .unwrap()
            .contains("There is no chat nobody")
    );
    setup.fake.chat("other", "x");
    let other = setup
        .chats
        .execute("other", args(send("own")), signal())
        .await;
    assert_eq!(other.error.unwrap(), "Another chat leads own.");
    let back = setup
        .chats
        .execute("own", args(send("lead")), signal())
        .await;
    assert!(back.error.unwrap().contains("That chat leads this one"));
}

#[tokio::test]
async fn a_restart_interrupts_what_was_working_and_tells_the_leader_only_when_allowed() {
    for allowed in [false, true] {
        let setup = setup().await;
        let id = setup.start(json!({})).await;
        setup.chats.dispose().await;
        lock(&setup.fake.0.busy).clear();
        let config = config(&setup.cwd.join("sandboxes"));
        let project = setup.cwd.join("project");
        let chats = ChatService::new(deps(&project, &setup.fake, config).await);
        chats.recover(allowed).await.unwrap();
        let link = setup.links()[0].take();
        assert_eq!(link["state"], "interrupted");
        assert_eq!(setup.wakes().len(), usize::from(allowed));
        chats.forget(&id).await.unwrap();
        assert_eq!(setup.links(), json!([]));
    }
}

#[tokio::test]
async fn the_list_says_how_many_chats_it_cut_and_missing_fields_are_named_together() {
    let setup = setup().await;
    let more = (1..33).map(|index| SessionSummary {
        ..summary(&format!("s_{index}"))
    });
    lock(&setup.fake.0.chats).extend(more);
    let list = setup.run(json!({ "operation": "list" })).await.output;
    assert!(list.contains("# Chats (33)"));
    assert!(list.contains("And 3 more. Narrow the list with query."));
    let missing = setup.run(json!({ "operation": "start" })).await;
    assert_eq!(missing.error.unwrap(), "start needs title, brief, model.");
    let folder = setup
        .chats
        .execute("lead", start(json!({ "folder": "/x" })), signal())
        .await;
    assert_eq!(folder.error.unwrap(), "folder needs computer.");
    let models = setup
        .run(json!({ "operation": "models", "query": "LED" }))
        .await
        .output;
    assert_eq!(
        models,
        "# Models (1)\n- model: test/led, reasoning: low, high"
    );
}

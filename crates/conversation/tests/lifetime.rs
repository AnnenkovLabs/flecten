//! Subagents outlive a gentle stop of who started them, and end with a forced one.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_events::command::StopMode;
use fl_events::provider::ModelEvent;
use fl_events::provider::StopReason;
use fl_events::{Command, Event, EventKind};
use fl_proto::subagents::{ChatPost, ChatTarget, SubagentUpdate};
use fl_tools_session::task_tool;
use serde_json::{Value, json};

use crate::support::*;

/// Who gets the stop: a chat of one agent, a chat of two, or only its Worker.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Owner {
    Agent,
    Chat,
    Worker,
}

const OWNERS: [Owner; 3] = [Owner::Agent, Owner::Chat, Owner::Worker];

/// Starts Milo beside the work and Lumi, whose report is waited for.
fn delegate() -> Turn {
    let task = |id: &str, background: bool| ModelEvent::ToolCall {
        id: id.into(),
        name: "task".into(),
        args: json!({ "agent": "scout", "prompt": id, "background": background }),
        extra_content: None,
    };
    let done = ModelEvent::Done {
        reason: StopReason::ToolUse,
        response: None,
    };
    vec![task("first", true), task("second", false), done]
}

/// A chat whose agent works with two subagents.
struct Team {
    chat: Chat,
    owner: Owner,
    signals: Arc<Mutex<Vec<Abort>>>,
    /// Lets the subagents report.
    reports: Gate,
}

impl Team {
    async fn at_work(owner: Owner, talker: Vec<Turn>, worker: Vec<Turn>) -> Self {
        let signals = Arc::<Mutex<Vec<Abort>>>::default();
        let reports = Gate::new();
        let (seen, open) = (signals.clone(), reports.clone());
        let team = runtime(child(move |request| {
            let (signal, open) = (request.signal.clone(), open.clone());
            lock(&seen).push(signal.clone());
            async move {
                tokio::select! {
                    _ = open.cancelled() => {}
                    _ = signal.cancelled() => {}
                }
                Ok(answer(r#"{"summary":"The report"}"#))
            }
        }));
        let turns = |first: Vec<Turn>, rest: Vec<Turn>| first.into_iter().chain(rest).collect();
        let talker = script(turns(vec![start("Work."), text("It runs.")], talker));
        let worker = script(turns(vec![delegate()], worker));
        let tools = vec![task_tool()];
        let project = if owner == Owner::Agent {
            Project::single(&worker, tools)
        } else {
            Project::new(&talker, &worker, tools)
        };
        lock(&project.options).subagent_runner = Some(team.factory);
        let chat = project.open().await;
        let run = chat.start(fl_events::command::RunCommand {
            prompt: "Delegate twice".into(),
            ..Default::default()
        });
        until("both subagents", || lock(&signals).len() == 2).await;
        if owner != Owner::Agent {
            run.await.unwrap();
        }
        Self {
            chat,
            owner,
            signals,
            reports,
        }
    }

    async fn stop(&self, mode: StopMode) {
        let worker_only = self.owner == Owner::Worker;
        let stop = Command::Stop {
            mode: Some(mode),
            worker_only,
        };
        self.chat.send(stop).await.unwrap();
        until("the stop", || !self.own("session.finished").is_empty()).await;
    }

    fn stopped(&self) -> Vec<bool> {
        lock(&self.signals).iter().map(Abort::is_aborted).collect()
    }

    /// Events of who started the subagents.
    fn own(&self, name: &str) -> Vec<EventKind> {
        if self.owner == Owner::Agent {
            self.chat.named(name)
        } else {
            self.chat.worker(name)
        }
    }

    /// Whether each subagent that ended was stopped.
    fn ends(&self) -> Vec<bool> {
        let ends = self.own("subagent.finished").into_iter();
        let ends = ends.filter_map(|kind| match kind {
            EventKind::SubagentFinished { cancelled, .. } => Some(cancelled),
            _ => None,
        });
        ends.collect()
    }

    /// Ids, names and pictures.
    fn members(&self) -> Vec<Value> {
        let started = self.own("subagent.started").into_iter();
        let started = started.filter_map(|kind| match kind {
            EventKind::SubagentStarted { subagent } => Some(json!(subagent)),
            _ => None,
        });
        started.collect()
    }

    async fn written(&self, name: &str) -> usize {
        self.chat.session.flush().await.unwrap();
        let is_it = |event: &&Event| match &event.kind {
            EventKind::WorkerEvent { event } => event.kind.name() == name,
            kind => kind.name() == name,
        };
        lock(&self.chat.logs.0).iter().filter(is_it).count()
    }
}

#[tokio::test]
async fn a_gentle_stop_leaves_the_subagents_and_each_can_be_stopped_by_itself() {
    for owner in OWNERS {
        let collect = |operation: &str, more: Value| {
            let mut args = json!({ "operation": operation });
            for (name, value) in more.as_object().into_iter().flatten() {
                args[name] = value.clone();
            }
            call(operation, "task", args)
        };
        let next = vec![
            collect("list", Value::Null),
            collect("wait", json!({ "id": "Lumi" })),
            summary("Collected."),
        ];
        let team = Team::at_work(owner, Vec::new(), next).await;
        team.stop(StopMode::Graceful).await;
        assert_eq!(team.stopped(), [false, false], "{owner:?}");
        assert!(team.chat.session.peek().jobs >= 2, "{owner:?}");
        assert!(!team.chat.session.is_running(), "{owner:?}");
        let members = team.members();
        assert_eq!(members[0]["name"], "Milo");
        assert_eq!(members[1]["name"], "Lumi");
        assert_ne!(members[0]["avatar"], members[1]["avatar"]);

        let id = members[0]["id"].as_str().unwrap().to_owned();
        let stop = team.chat.send(Command::SubagentStop { id }).await.unwrap();
        assert_eq!(stop, json!({ "stopped": true }));
        assert_eq!(team.stopped(), [true, false], "{owner:?}");
        team.reports.cancel();
        until("both ends", || team.ends().len() == 2).await;
        assert_eq!(team.ends(), [true, false], "{owner:?}");
        assert_eq!(team.written("subagent.started").await, 2);
        assert_eq!(team.written("subagent.finished").await, 2);
        if owner == Owner::Agent {
            team.chat.run("Collect the reports").await;
            let collected = team.chat.results(team.chat.named("tool.finished"), "task");
            let collected: Vec<_> = collected.iter().map(|result| &result.output).collect();
            let [.., list, report] = &collected[..] else {
                panic!("{collected:?}");
            };
            assert!(list.contains(r#""name":"Lumi""#), "{list}");
            assert!(report.contains("The report"), "{report}");
            assert_eq!(team.stopped().len(), 2, "nobody new");
        }
    }
}

#[tokio::test]
async fn a_forced_stop_ends_the_subagents_at_once() {
    for owner in OWNERS {
        let team = Team::at_work(owner, Vec::new(), Vec::new()).await;
        team.stop(StopMode::Force).await;
        assert_eq!(team.stopped(), [true, true], "{owner:?}");
        assert_eq!(team.chat.session.peek().jobs, 0, "{owner:?}");
        until("the chat rests", || !team.chat.session.is_busy()).await;
        until("both ends", || team.ends().len() == 2).await;
        assert_eq!(team.ends(), [true, true], "{owner:?}");
        assert_eq!(team.written("subagent.finished").await, 2);
    }
}

#[tokio::test]
async fn the_talker_can_stop_the_worker_with_its_subagents_and_start_again() {
    let stop = call("stop", "worker", json!({ "operation": "stop" }));
    let talker = vec![stop, start("A fresh task."), text("It runs again.")];
    let team = Team::at_work(Owner::Chat, talker, vec![summary("Fresh.")]).await;
    team.chat.run("Stop it and start again").await;
    assert_eq!(team.stopped(), [true, true]);
    let controls = team
        .chat
        .results(team.chat.named("tool.finished"), "worker");
    assert!(controls.iter().all(|result| result.ok), "{controls:?}");
    until("the fresh work", || team.chat.phase() == "accepted").await;
    until("the chat rests", || !team.chat.session.is_busy()).await;
}

#[tokio::test]
async fn new_work_starts_beside_old_subagents_and_a_stop_of_the_idle_chat_ends_them() {
    let talker = vec![start("Another task."), text("It runs too.")];
    let team = Team::at_work(Owner::Worker, talker, vec![summary("Another.")]).await;
    team.stop(StopMode::Graceful).await;
    assert_eq!(team.stopped(), [false, false]);
    team.chat.run("Start another task").await;
    until("the other work", || team.chat.phase() == "accepted").await;
    let controls = team
        .chat
        .results(team.chat.named("tool.finished"), "worker");
    assert!(controls.iter().all(|result| result.ok), "{controls:?}");
    until("the chat rests", || !team.chat.session.is_running()).await;
    assert_eq!(team.stopped(), [false, false]);
    team.chat.stop(false).await;
    assert_eq!(team.stopped(), [true, true]);
    assert_eq!(team.chat.session.peek().jobs, 0);
    assert!(!team.chat.session.is_busy());
}

#[tokio::test]
async fn a_message_to_two_subagents_reaches_each_of_them_once() {
    let team = Team::at_work(Owner::Chat, Vec::new(), Vec::new()).await;
    let ids: Vec<String> = team
        .members()
        .iter()
        .map(|member| member["id"].as_str().unwrap().to_owned())
        .collect();
    let message = ChatPost {
        target: ChatTarget::Direct {
            ids: [ids[0].clone(), ids[1].clone()],
        },
        text: "Coordinate".into(),
        reply_to: None,
    };
    let message = Command::SubagentMessage { message };
    let receipt = team.chat.send(message).await.unwrap();
    assert_eq!(receipt["state"], "queued");
    let posts: Vec<_> = team
        .own("subagent.event")
        .into_iter()
        .filter_map(|kind| {
            let EventKind::SubagentEvent { id, event, .. } = kind else {
                return None;
            };
            match event.kind {
                EventKind::SubagentUpdate {
                    update: SubagentUpdate::Message { message },
                } => Some((id, json!(message))),
                _ => None,
            }
        })
        .collect();
    let owners: Vec<_> = posts.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(owners, ids);
    for (_, message) in &posts {
        assert_eq!(message["id"], receipt["id"]);
        assert_eq!(message["from"]["id"], "user");
    }
    team.chat.stop(false).await;
}

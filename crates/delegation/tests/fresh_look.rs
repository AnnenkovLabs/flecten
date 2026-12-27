use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, Error, json::stringify};
use fl_delegation::fresh_look::{FreshLookRun, run_until_agreed};
use fl_delegation::subagents::SubagentTasks;
use fl_events::subagent::SubagentChildResult;
use fl_events::{EventKind, Usage};
use fl_ports::{LoopResult, LoopStop, SubagentChildRequest, SubagentHost, ToolContext, codes};
use serde_json::json;

use crate::support::{Events, answer, asked, child, context, runtime, tool};

/// One pass of the author: what it calls and how it reports.
type Pass = (Vec<EventKind>, &'static str);

struct Play {
    run: FreshLookRun,
    looks: Arc<Mutex<Vec<SubagentChildRequest>>>,
    events: Events,
    tasks: SubagentTasks,
    reopened: Arc<AtomicUsize>,
}

fn write(path: &str) -> EventKind {
    tool("write", json!({"path": path}), "Written")
}

fn agree() -> SubagentChildResult {
    answer(r#"{"verdict":"agree","reason":""}"#)
}

fn object(reason: &str) -> SubagentChildResult {
    answer(&stringify(
        &json!({"verdict": "disagree", "reason": reason}),
    ))
}

/// An answer of `None` waits for a stop.
fn play(passes: Vec<Pass>, answers: Vec<Option<SubagentChildResult>>) -> Play {
    let (events, reopened) = (Events::default(), Arc::new(AtomicUsize::new(0)));
    let looks: Arc<Mutex<Vec<SubagentChildRequest>>> = Arc::default();
    let (seen, answers) = (looks.clone(), Mutex::new(VecDeque::from(answers)));
    let run_child = child(move |request| {
        let signal = request.signal.clone();
        seen.lock().unwrap().push(request);
        let answer = answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("an expected look");
        async move {
            let Some(answer) = answer else {
                signal.cancelled().await;
                return Ok(SubagentChildResult {
                    error: Some("aborted".into()),
                    ..SubagentChildResult::default()
                });
            };
            Ok(answer)
        }
    });
    let tasks = SubagentTasks::new(events.sink());
    let tool_context = ToolContext {
        subagents: Some(Arc::new(tasks.clone())),
        subagent_runner: Some(runtime(run_child).factory),
        ..context()
    };
    let (passes, count) = (Mutex::new(VecDeque::from(passes)), reopened.clone());
    let run = FreshLookRun {
        run_pass: Arc::new(move |emit, earlier| {
            let (calls, summary) = passes
                .lock()
                .unwrap()
                .pop_front()
                .expect("an expected pass");
            calls.into_iter().for_each(|event| emit(event));
            let (turns, messages) = earlier.map_or((0, vec![asked("Build a garage")]), |r| {
                (r.turns, r.messages)
            });
            let result = LoopResult {
                stop_reason: LoopStop::Done,
                summary: summary.to_owned(),
                turns: turns + 1,
                usage: Usage::default(),
                done: None,
                last_text: String::new(),
                messages,
            };
            Box::pin(async { Ok(result) })
        }),
        wants_look: Arc::new(|| Box::pin(async { true })),
        budget_exhausted: None,
        reopen_goal: Some(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        })),
        tool_context,
        emit: events.sink(),
        signal: Abort::new(),
        stop_signal: Some(Abort::new()),
    };
    Play {
        run,
        looks,
        events,
        tasks,
        reopened,
    }
}

fn contains(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part} is not in {text}");
    }
}

impl Play {
    async fn result(&self) -> LoopResult {
        run_until_agreed(self.run.clone()).await.unwrap()
    }

    fn material(&self, look: usize) -> String {
        self.looks.lock().unwrap()[look].messages[0]
            .as_user()
            .unwrap()
            .content
            .clone()
    }
}

#[tokio::test]
async fn an_objection_sends_the_author_back_until_the_look_agrees() {
    let play = play(
        vec![
            (vec![write("garage.txt")], "The garage is ready."),
            (vec![write("door.txt")], "The door opens now."),
        ],
        vec![
            Some(object("There is no {{reason}} $& door.")),
            Some(agree()),
        ],
    );
    let result = play.result().await;
    assert_eq!((result.stop_reason, result.turns), (LoopStop::Done, 2));
    assert_eq!(result.summary, "The door opens now.");
    let first = play.material(0);
    contains(
        &first,
        &["Build a garage", "The garage is ready.", "- garage.txt"],
    );
    assert!(!first.contains("Earlier objection"));
    let second = play.material(1);
    contains(
        &second,
        &[
            "- door.txt",
            "There is no {{reason}} $& door.",
            "The door opens now.",
        ],
    );
    let notice = result.messages.last().unwrap().as_user().unwrap();
    assert!(notice.synthetic && notice.content.contains("There is no {{reason}} $& door."));
    assert_eq!(play.reopened.load(Ordering::Relaxed), 1);
    let sent_back = |event: &EventKind| matches!(event, EventKind::TurnFinished { turn: 1, reason } if reason == "critic_repair");
    assert_eq!(
        play.events
            .all()
            .iter()
            .filter(|event| sent_back(event))
            .count(),
        1
    );
    let look = play.looks.lock().unwrap()[0].clone();
    assert!(look.chat.is_none() && look.parent_context.is_none());
    assert_eq!(look.spec.id, "fresh-look");
    assert_eq!(
        look.allowed_tools,
        ["read", "media_read", "grep", "glob", "lsp"]
    );
    assert_eq!(
        play.tasks.inbox().notices(),
        "",
        "the author hears the opinion, not the child"
    );
}

#[tokio::test]
async fn an_author_that_does_nothing_new_ends_the_run_with_both_positions() {
    let look = || tool("glob", json!({"pattern": "*.nothing"}), "");
    let tick = tool("todo", json!({"items": []}), "Saved");
    let play = play(
        vec![
            (vec![look()], "Ready."),
            (vec![look(), tick], "A door was never requested."),
        ],
        vec![Some(object("There is no door."))],
    );
    let summary = play.result().await.summary;
    assert!(summary.starts_with("A door was never requested.\n\nThe author considers this"));
    assert!(summary.ends_with("\n\nThere is no door."));
}

#[tokio::test]
async fn a_look_that_does_not_take_place_is_reported() {
    let failed = SubagentChildResult {
        error: Some("Provider is down.".into()),
        ..answer("")
    };
    let broken = play(vec![(vec![], "Ready.")], vec![Some(failed)]);
    let note = "Ready.\n\nThe independent look at this result did not take place: ";
    assert_eq!(
        broken.result().await.summary,
        format!("{note}Provider is down.")
    );

    let mut poor = play(vec![(vec![], "Ready.")], vec![]);
    poor.run.budget_exhausted = Some(Arc::new(|| Some("The budget is spent.".to_owned())));
    assert_eq!(
        poor.result().await.summary,
        format!("{note}The budget is spent.")
    );

    let mut alone = play(vec![(vec![], "Ready.")], vec![]);
    alone.run.tool_context.subagents = None;
    let reason = "no reviewer is available in this session";
    assert_eq!(alone.result().await.summary, format!("{note}{reason}"));

    let mut other = play(vec![(vec![], "Ready.")], vec![]);
    other.run.wants_look = Arc::new(|| Box::pin(async { false }));
    assert_eq!(other.result().await.summary, "Ready.");
}

#[tokio::test]
async fn a_stop_ends_the_look_and_the_end_of_the_budget_keeps_the_result() {
    let end = |play: &Play, signal: Abort, reason: Error| {
        let looks = play.looks.clone();
        async move {
            while looks.lock().unwrap().is_empty() {
                tokio::task::yield_now().await;
            }
            signal.abort(reason);
        }
    };
    let stopped = play(vec![(vec![], "Ready.")], vec![None]);
    let signal = stopped.run.stop_signal.clone().unwrap();
    let stop = end(&stopped, signal, Error::cancelled());
    let (result, ()) = tokio::join!(stopped.result(), stop);
    assert_eq!(result.stop_reason, LoopStop::Stopped);

    let spent = play(vec![(vec![], "Ready.")], vec![None]);
    let stop = end(
        &spent,
        spent.run.signal.clone(),
        Error::new(codes::BUDGET, "Time is over"),
    );
    let run = async {
        tokio::time::timeout(Duration::from_secs(5), spent.result())
            .await
            .expect("an end")
    };
    let (result, ()) = tokio::join!(run, stop);
    assert_eq!(result.stop_reason, LoopStop::Done);
    assert!(result.summary.starts_with("Ready.\n\nThe independent look"));
    assert_eq!(spent.tasks.running(), 0);
}

//! The logical pages of a Worker.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fl_agent_context::PageRuntime;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::event::RunRole;
use fl_events::{EventKind, Message};
use fl_memory::{PageWriter, PageWriterOptions};
use fl_ports::testing::{FakeTool, Turn};
use fl_ports::{LoopStop, PageArchive, PageSink, ResponseFormat, SteeringMessage};
use serde_json::{Value, json};

use crate::registry::Registry;
use crate::support::{Chat, answered, call, calls, chat, roles, says};

/// Keeps the pages, or fails like a full disk.
#[derive(Default)]
struct Sink {
    pages: Mutex<Vec<String>>,
    broken: bool,
}

impl PageSink for Sink {
    fn write(
        &self,
        page: u32,
        markdown: String,
        _: Option<String>,
        _: Abort,
    ) -> BoxFuture<'_, Result<Option<PathBuf>>> {
        self.pages.lock().unwrap().push(markdown);
        let written = match self.broken {
            true => Err(Error::internal("disk failed")),
            false => Ok(Some(PathBuf::from(format!("pages/{page}.md")))),
        };
        Box::pin(async { written })
    }

    fn count(&self) -> BoxFuture<'_, Result<u32>> {
        Box::pin(async { Ok(0) })
    }

    fn logs_dir(&self) -> Option<PathBuf> {
        None
    }

    fn archive(&self) -> Option<Arc<dyn PageArchive>> {
        None
    }
}

fn context_tool() -> FakeTool {
    FakeTool {
        answer: Arc::new(|args, context| {
            let pages = context.context_pages.clone().expect("the pages of the run");
            Box::pin(async move {
                let access = Arc::new(|_| -> BoxFuture<'static, bool> { Box::pin(async { true }) });
                Ok(pages.execute(args, access).await)
            })
        }),
        ..FakeTool::new("context", "")
    }
}

fn worker(turns: Vec<Turn>, sink: Arc<Sink>) -> Chat {
    let mut chat = chat(turns, vec![context_tool(), FakeTool::new("look", "seen")]);
    let base = &mut chat.run.options.base;
    base.role = Some(RunRole::Worker);
    set_sink(&mut chat, sink);
    chat
}

fn set_sink(chat: &mut Chat, sink: Arc<Sink>) {
    let base = &mut chat.run.options.base;
    let writer = PageWriterOptions {
        // Without a provider that answers, the page is written from the history itself.
        provider: fl_ports::testing::ScriptedProvider::new(Vec::new()),
        max_output_tokens: 2000,
        context_window: 100_000,
        reasoning: None,
        sink: Some(sink),
        memory_checkpoint: None,
        on_event: Some(base.emit.clone()),
    };
    base.page_writer = Some(Arc::new(PageWriter::new(writer, 0)));
}

fn page(id: &str, args: Value) -> Turn {
    calls(vec![call(id, "context", args)])
}

fn begin(title: &str) -> Value {
    json!({"op": "begin", "title": title, "objective": format!("Implement {title} only.")})
}

fn complete() -> Value {
    json!({"op": "complete", "summary": "Verified", "evidence": ["File saved"], "next": "Next block"})
}

fn runtime(chat: &Chat) -> PageRuntime {
    PageRuntime::new(chat.run.options.history.reader(), None, Vec::new())
}

fn compactions(chat: &Chat) -> usize {
    let events = chat.events().into_iter();
    events
        .filter(|event| matches!(event, EventKind::ContextCompacted(_)))
        .count()
}

#[tokio::test]
async fn a_finished_page_becomes_a_summary_before_the_next_request() {
    let turns = vec![
        page("1", begin("Auth")),
        calls(vec![call("2", "look", json!({}))]),
        page("3", complete()),
        says("<summary>Both done</summary>"),
    ];
    let chat = worker(turns, Arc::default());
    let result = chat.go().await.unwrap();
    assert_eq!(
        (result.stop_reason, compactions(&chat)),
        (LoopStop::Done, 1)
    );
    let requests = chat.provider.requests();
    assert_eq!(answered(&requests[2].messages), ["1", "2"]);
    assert!(answered(&requests[3].messages).is_empty());
    assert!(!runtime(&chat).pending());
}

#[tokio::test]
async fn a_blocked_page_ends_the_run_with_its_blocker_and_stays_open() {
    let blocked = json!({
        "op": "block", "summary": "The fixture is missing.",
        "evidence": ["read said so"], "next": "Provide it.",
    });
    let chat = worker(
        vec![page("1", begin("Auth")), page("2", blocked)],
        Arc::default(),
    );
    let result = chat.go().await.unwrap();
    assert_eq!((result.stop_reason, result.turns), (LoopStop::End, 2));
    assert!(result.done.is_none());
    assert_eq!(
        result.summary,
        "# Logical page blocked\n\nThe fixture is missing.\n\n## Evidence\n\n- read said so\n\n## Next step\n\nProvide it."
    );
    assert_eq!(chat.reasons(), ["tool_use", "page_blocked"]);
    let pages = runtime(&chat);
    assert_eq!(pages.active().unwrap().title, "Auth");
    assert!(!pages.pending() && pages.can_finish());
}

#[tokio::test]
async fn a_page_that_cannot_be_saved_waits_for_the_next_run() {
    let broken = Arc::new(Sink {
        broken: true,
        ..Sink::default()
    });
    let mut chat = worker(
        vec![page("1", begin("Auth")), page("2", complete())],
        broken,
    );
    let error = chat.go().await.unwrap_err();
    assert!(
        error.message.starts_with("Logical page checkpoint failed"),
        "{}",
        error.message
    );
    assert!(runtime(&chat).pending());
    assert_eq!(answered(&chat.run.options.history.messages()), ["1", "2"]);

    set_sink(&mut chat, Arc::default());
    chat.provider.push(says("<summary>Resumed</summary>"));
    chat.run.prompt = "Resume".to_owned();
    chat.go().await.unwrap();
    let requests = chat.provider.requests();
    assert!(answered(&requests.last().unwrap().messages).is_empty());
    assert!(!runtime(&chat).pending());
}

fn final_page() -> Vec<Turn> {
    let mut end = complete();
    end["finalResult"] = json!("The exact conclusion.");
    vec![page("1", begin("Explain")), page("2", end)]
}

#[tokio::test]
async fn a_prepared_answer_is_published_without_another_request() {
    let sink = Arc::<Sink>::default();
    let mut chat = worker(final_page(), sink.clone());
    chat.run.options.max_turns = 2;
    let result = chat.go().await.unwrap();
    assert_eq!((result.stop_reason, result.turns), (LoopStop::Done, 2));
    assert_eq!(result.summary, "The exact conclusion.");
    assert_eq!(chat.provider.requests().len(), 2);
    let last = result.messages.last().unwrap();
    assert_eq!(last.content(), "<summary>The exact conclusion.</summary>");
    assert!(sink.pages.lock().unwrap()[0].contains("The exact conclusion."));
}

#[tokio::test]
async fn a_prepared_answer_cannot_go_past_the_acceptance() {
    let mut chat = worker(final_page(), Arc::default());
    chat.run.options.max_turns = 2;
    let guard = || Some("The artifact is missing".to_owned());
    chat.run.options.completion_guard = Some(Arc::new(guard));
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::MaxTurns);
    assert!(result.done.is_none());
    assert_eq!(
        result.messages.last().unwrap().content(),
        "The artifact is missing"
    );
}

#[tokio::test]
async fn an_open_page_does_not_hold_back_the_answer() {
    let turns = vec![page("1", begin("Auth")), says("<summary>Done</summary>")];
    let chat = worker(turns, Arc::default());
    let result = chat.go().await.unwrap();
    assert_eq!(chat.reasons(), ["tool_use", "done"]);
    assert_eq!((result.summary.as_str(), compactions(&chat)), ("Done", 0));
}

#[tokio::test]
async fn a_dead_end_is_left_and_the_page_stays_open() {
    let turns = vec![
        page("1", begin("Auth")),
        calls(vec![call("2", "look", json!({}))]),
        page(
            "3",
            json!({"op": "rewind", "summary": "Wrong branch", "next": "Inspect real.ts"}),
        ),
        says("<summary>Back on track</summary>"),
    ];
    let chat = worker(turns, Arc::default());
    let result = chat.go().await.unwrap();
    assert_eq!(
        (result.stop_reason, compactions(&chat)),
        (LoopStop::Done, 0)
    );
    let sent = &chat.provider.requests()[3].messages;
    assert!(!answered(sent).contains(&"2"));
    let note = "[Context Rewound]\nSummary: Wrong branch";
    assert!(sent.iter().any(|message| message.content().contains(note)));
    assert_eq!(runtime(&chat).active().unwrap().title, "Auth");
}

#[tokio::test]
async fn a_page_opens_before_the_reads_beside_it_and_they_run_together() {
    let (open, most) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(0)));
    let order = Arc::new(Mutex::new(Vec::new()));
    let (count, top, log) = (open.clone(), most.clone(), order.clone());
    let mut look = FakeTool::new("look", "");
    look.answer = Arc::new(move |_, context| {
        let (count, top) = (count.clone(), top.clone());
        let active = context.context_pages.is_some();
        log.lock().unwrap().push(active);
        Box::pin(async move {
            let now = {
                let mut count = count.lock().unwrap();
                *count += 1;
                *count
            };
            {
                let mut top = top.lock().unwrap();
                *top = now.max(*top);
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            *count.lock().unwrap() -= 1;
            Ok(fl_events::ToolResult::ok("seen".to_owned()))
        })
    });
    let looks = [
        call("2", "look", json!({"at": 1})),
        call("3", "look", json!({"at": 2})),
    ];
    let first = [call("1", "context", begin("Read files"))]
        .into_iter()
        .chain(looks);
    let turns = vec![
        calls(first.collect()),
        page("4", complete()),
        says("<summary>x</summary>"),
    ];
    let mut chat = worker(turns, Arc::default());
    let tools = vec![context_tool(), look];
    chat.run.options.base.tools = Arc::new(Registry::new(tools));
    let result = chat.go().await.unwrap();
    assert_eq!(
        (result.stop_reason, *most.lock().unwrap()),
        (LoopStop::Done, 2)
    );
    assert_eq!(order.lock().unwrap().len(), 2);
    assert_eq!(
        answered(&chat.provider.requests()[1].messages),
        ["1", "2", "3"]
    );
}

#[tokio::test]
async fn a_message_between_pages_is_heard() {
    let mut chat = worker(
        vec![
            page("1", begin("Auth")),
            page("2", complete()),
            says("<summary>x</summary>"),
        ],
        Arc::default(),
    );
    let count = Mutex::new(0);
    chat.run.options.take_steering = Some(Arc::new(move || {
        let mut count = count.lock().unwrap();
        *count += 1;
        let messages = (*count == 3).then(|| SteeringMessage {
            text: "Also the logout".to_owned(),
            ..SteeringMessage::default()
        });
        Box::pin(async move { Ok(messages.into_iter().collect()) })
    }));
    chat.go().await.unwrap();
    let requests = chat.provider.requests();
    let sent = &requests[2].messages;
    assert!(
        sent.last()
            .unwrap()
            .content()
            .starts_with("Also the logout")
    );
    assert!(roles(sent).iter().all(|role| *role == "user"));
}

#[tokio::test]
async fn a_talker_has_no_pages() {
    let seen = Arc::new(Mutex::new(None));
    let log = seen.clone();
    let mut tool = FakeTool::new("context", "");
    tool.answer = Arc::new(move |_, context| {
        *log.lock().unwrap() = Some(context.context_pages.is_some());
        Box::pin(async { Ok(fl_events::ToolResult::default()) })
    });
    let mut chat = chat(vec![page("1", json!({})), says("ok")], vec![]);
    chat.run.options.base.tools = Arc::new(Registry::new(vec![tool]));
    chat.run.options.base.role = Some(RunRole::Talker);
    chat.run.options.response_format = Some(ResponseFormat::Conversation);
    chat.go().await.unwrap();
    assert_eq!(*seen.lock().unwrap(), Some(false));
    assert!(matches!(
        chat.run.options.history.messages()[0],
        Message::User(_)
    ));
}

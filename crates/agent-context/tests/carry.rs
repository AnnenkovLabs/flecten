//! What is known stays known through one compaction after another.

use std::sync::Arc;

use fl_agent_context::{CompactionRequest, compact_context_if_needed};
use fl_base::testing::temp_dir;
use fl_base::{Abort, Error};
use fl_events::context_summary::ContextSummary;
use fl_events::event::CompactionSource;
use fl_events::provider::ModelRequest;
use fl_events::{Message, UserMessage};
use fl_ports::testing::{ScriptedProvider, text_turn};
use fl_ports::{ModelProvider, ModelStream, OnRateLimit};
use fl_proto::compaction::CompactionReason;
use serde_json::json;

use crate::support::{Bench, answer, bench, long_page, output, page, pages, person, with_writer};

fn said(text: &str) -> Message {
    UserMessage {
        memory_source: Some(text.to_owned()),
        ..person(text).as_user().unwrap().clone()
    }
    .into()
}

fn checked(command: &str, result: &str) -> [Message; 2] {
    let call = answer("", &[(command, "bash", json!({ "command": command }))]);
    [call, output(command, "bash", result)]
}

fn work(turns: usize) -> Vec<Message> {
    long_page(turns, 400).split_off(1)
}

async fn compact(chat: &mut Bench) -> (String, ContextSummary) {
    chat.request(CompactionRequest::default());
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted);
    let first = chat.history.messages()[0].as_user().unwrap().clone();
    (first.content, *first.context_summary.unwrap())
}

#[tokio::test]
async fn checks_and_requests_outlive_a_second_compaction() {
    let folder = temp_dir();
    let original = "Fix the helper. Preserve data/user-draft.md exactly.";
    let steering = "Keep the public API. Only fix empty input.";
    let mut messages = vec![said(original)];
    messages.extend(work(16));
    messages.extend(checked("bun test", "42 pass, exit code 0"));
    messages.push(said(steering));
    let mut chat = bench(&folder, 30_000, messages);
    let (text, summary) = compact(&mut chat).await;
    assert!(
        text.contains("42 pass, exit code 0") && text.contains("## Changed"),
        "{text}"
    );
    assert_eq!(summary.original_request.as_deref(), Some(original));

    let more = work(12)
        .into_iter()
        .chain(checked("bun run check", "0 errors, exit code 0"));
    for message in more.chain([person("Finish the task")]) {
        chat.history.push(message);
    }
    let (text, summary) = compact(&mut chat).await;
    assert_eq!(summary.page, 2);
    for kept in ["42 pass, exit code 0", "0 errors, exit code 0", steering] {
        assert!(text.contains(kept), "{kept}: {text}");
    }
    assert!(
        !text.contains("User: Context summary") && !text.contains("User asked: Context summary"),
        "{text}"
    );
    assert_eq!(summary.original_request.as_deref(), Some(original));
    assert_eq!(summary.latest_request.as_deref(), Some(steering));
}

#[tokio::test]
async fn four_pages_without_a_model_keep_the_first_result() {
    let folder = temp_dir();
    let original = "Context summary from earlier work is the document title. Preserve the API.";
    let mut chat = bench(&folder, 30_000, vec![said(original)]);
    with_writer(&mut chat);
    for phase in 1..=4 {
        let done = checked(&format!("check-{phase}"), &format!("Phase {phase} passed"));
        let next = said(&format!("Continue phase {}", phase + 1));
        for message in work(8).into_iter().chain(done).chain([next]) {
            chat.history.push(message);
        }
        chat.provider.push(text_turn("invalid summary"));
        let (text, summary) = compact(&mut chat).await;
        assert!(
            text.contains("Phase 1 passed") && text.contains(&format!("Phase {phase} passed")),
            "{text}"
        );
        assert!(
            !text.contains("User: Context summary from earlier work (older turns"),
            "{text}"
        );
        assert_eq!(summary.original_request.as_deref(), Some(original));
        assert_eq!(
            summary.latest_request,
            (phase > 1)
                .then(|| format!("Continue phase {phase}"))
                .or(Some(original.to_owned()))
        );
        assert_eq!(summary.page, phase);
    }
}

/// A person who stops the run while the summary is written.
struct Stopping(Abort, Arc<ScriptedProvider>);

impl ModelProvider for Stopping {
    fn id(&self) -> &str {
        self.1.id()
    }
    fn model(&self) -> &str {
        self.1.model()
    }
    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        limit: Option<OnRateLimit>,
    ) -> ModelStream {
        self.0.cancel();
        self.1.stream(request, signal, limit)
    }
}

#[tokio::test]
async fn a_stop_is_no_failure_of_the_summary() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 30_000, pages());
    chat.options.limits.working_set_tokens = Some(4_000);
    let calm = chat.options.provider.clone();
    for _ in 0..3 {
        let stop = Abort::new();
        chat.options.provider = Arc::new(Stopping(stop.clone(), chat.provider.clone()));
        chat.options.stop_signal = Some(stop);
        with_writer(&mut chat);
        chat.provider.push(vec![Err(Error::cancelled())]);
        let _ = compact_context_if_needed(&chat.history, &chat.options).await;
        assert_eq!(chat.history.len(), pages().len());
    }
    assert_eq!(chat.ends(), [CompactionReason::Aborted; 3]);
    assert_eq!(chat.options.breaker.lock().unwrap().failures, 0);

    (chat.options.provider, chat.options.stop_signal) = (calm, None);
    with_writer(&mut chat);
    chat.provider.push(text_turn(&page("Read the parser.")));
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted);
    let writer = chat.options.page_writer.as_ref().unwrap();
    assert_eq!(writer.last().unwrap().source, CompactionSource::Model);
}

#[tokio::test]
async fn an_open_page_goes_on_after_a_compaction() {
    let folder = temp_dir();
    let begin = json!({ "op": "begin", "title": "Dashboard shell", "objective": "Build it." });
    let mut messages = vec![
        person("Build dashboard"),
        answer("", &[("b", "context", begin)]),
    ];
    messages.push(output("b", "context", "Page opened"));
    messages.extend([
        answer(&"Analysis so far. ".repeat(300), &[]),
        person("Preserve the API"),
    ]);
    let mut chat = bench(&folder, 100_000, messages);
    let (text, _) = compact(&mut chat).await;
    assert!(
        text.contains("## Active logical page\nDashboard shell"),
        "{text}"
    );
    let state = fl_context::page_state(&chat.history.messages(), &|_| false);
    assert_eq!(state.active.unwrap().title, "Dashboard shell");
}

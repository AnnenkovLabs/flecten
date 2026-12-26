use std::sync::Arc;

use fl_agent_context::{CompactionRequest, compact_context_if_needed};
use fl_base::testing::temp_dir;
use fl_base::{Abort, Error};
use fl_events::event::{CompactionSource, SummaryStage};
use fl_events::provider::{ModelRequest, ToolChoice};
use fl_events::{EventKind, Message};
use fl_ports::testing::{ScriptedProvider, text_turn, tool_turn};
use fl_ports::{ModelProvider, ModelStream, OnRateLimit};
use serde_json::json;

use crate::support::{
    Bench, Marking, answer, bench, compacted, long_page, page, person, with_writer,
};

/// The scripted provider under the name of another one.
struct Named(&'static str, Arc<ScriptedProvider>);

impl ModelProvider for Named {
    fn id(&self) -> &str {
        self.0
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
        self.1.stream(request, signal, limit)
    }
}

fn two_pages() -> Vec<Message> {
    let mut messages = long_page(3, 2_000);
    messages.extend([answer("Fixed.", &[]), person("Now the lexer.")]);
    messages
}

fn failures(chat: &Bench) -> Vec<(SummaryStage, String)> {
    let failure = |event| match event {
        EventKind::ContextSummaryFailed { stage, reason } => Some((stage, reason)),
        _ => None,
    };
    chat.events().into_iter().filter_map(failure).collect()
}

#[tokio::test]
async fn the_model_summarizes_on_its_own_cache() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 100_000, two_pages());
    with_writer(&mut chat);
    chat.provider.push(text_turn(&page("Read the parser.")));
    chat.request(CompactionRequest {
        focus: Some("lexer rules".to_owned()),
        ..CompactionRequest::default()
    });
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();

    let requests = chat.provider.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    // The start is what the model saw before, untouched.
    let before = two_pages();
    assert_eq!(
        request.messages[..before.len() - 1],
        before[..before.len() - 1]
    );
    assert_eq!(request.system, "You are the agent.");
    assert_eq!(request.tools.len(), 1);
    assert_eq!(request.tool_choice, Some(ToolChoice::None));
    let session = &chat.options.tool_context.session_id;
    assert_eq!(request.prompt_cache_key, Some(format!("flecten:{session}")));
    let format = request.response_format.as_ref().unwrap();
    assert_eq!((&*format.name, format.strict), ("page_summary", false));
    let last = request.messages.last().unwrap().as_user().unwrap();
    assert!(last.synthetic && last.ephemeral);
    assert!(last.content.contains("# Response schema\n\n"));
    assert!(
        last.content
            .ends_with("\n\nFocus the summary on: lexer rules")
    );

    let event = compacted(&chat);
    assert_eq!(event.source, Some(CompactionSource::Model));
    assert_eq!((event.page, event.fallback), (Some(1), None));
    assert_eq!(event.focus.as_deref(), Some("lexer rules"));
    // People read the page, without the instructions around it.
    assert!(event.display_summary.is_some());
    assert!(chat.text(0).contains("Read the parser."));
    assert_eq!(chat.text(1), "Now the lexer.");
}

#[tokio::test]
async fn anthropic_gets_the_same_headers_as_before() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 100_000, two_pages());
    chat.options.provider = Arc::new(Named("anthropic", chat.provider.clone()));
    with_writer(&mut chat);
    chat.provider.push(text_turn(&page("Done.")));
    chat.request(CompactionRequest::default());
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    let request = &chat.provider.requests()[0];
    assert_eq!(
        (&request.tool_choice, &request.response_format),
        (&None, &None)
    );
}

#[tokio::test]
async fn a_refused_format_and_refused_calls_get_one_more_request_each() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 100_000, two_pages());
    with_writer(&mut chat);
    let refused = Error::invalid("no json_schema here").with_status(400);
    chat.provider.push(vec![Err(refused)]);
    chat.provider
        .push(tool_turn(7, &[("read", json!({"path": "x"}))]));
    chat.provider.push(text_turn(&page("Done.")));
    chat.request(CompactionRequest::default());
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();

    let requests = chat.provider.requests();
    let formats: Vec<bool> = requests
        .iter()
        .map(|each| each.response_format.is_some())
        .collect();
    assert_eq!(formats, [true, false, false]);
    let (second, third) = (&requests[1].messages, &requests[2].messages);
    assert_eq!(third.len(), second.len() + 2);
    assert_eq!(third[..second.len()], second[..]);
    let result = third.last().unwrap().as_tool().unwrap();
    assert_eq!(
        (&*result.tool_call_id, result.is_error),
        ("call_7", Some(true))
    );
    assert_eq!(compacted(&chat).source, Some(CompactionSource::Model));
}

#[tokio::test]
async fn a_failed_summary_is_made_without_the_model() {
    let folder = temp_dir();
    let cases = [
        (
            vec![Err(Error::invalid("bad key").with_status(401))],
            SummaryStage::Provider,
        ),
        (text_turn("I cannot."), SummaryStage::Schema),
    ];
    for (turn, stage) in cases {
        let mut chat = bench(&folder, 100_000, two_pages());
        with_writer(&mut chat);
        chat.provider.push(turn);
        chat.request(CompactionRequest::default());
        compact_context_if_needed(&chat.history, &chat.options)
            .await
            .unwrap();
        assert_eq!(chat.provider.requests().len(), 1);
        assert_eq!(failures(&chat)[0].0, stage);
        let event = compacted(&chat);
        assert_eq!(event.source, Some(CompactionSource::Deterministic));
        assert_eq!((event.fallback, event.page), (Some(true), None));
        assert!(chat.text(0).contains("Fix the parser."));
    }
}

#[tokio::test]
async fn the_focus_of_a_person_reaches_the_model_in_its_language() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 100_000, two_pages());
    with_writer(&mut chat);
    chat.options.language = Some(Arc::new(Marking { broken: false }));
    chat.provider.push(text_turn(&page("Read the parser.")));
    chat.request(CompactionRequest {
        focus: Some("тесты".to_owned()),
        ..CompactionRequest::default()
    });
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    let requests = chat.provider.requests();
    let asked = requests[0].messages.last().unwrap().content();
    assert!(
        asked.ends_with("Focus the summary on: en(тесты)"),
        "{asked}"
    );
}

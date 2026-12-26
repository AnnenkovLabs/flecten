use std::sync::{Arc, Mutex};

use fl_base::{Abort, Error};
use fl_context::{PROFILE_4, SummarizeContext};
use fl_events::event::CompactionSource;
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::{EventKind, Message};
use fl_memory::{PageWriter, PageWriterOptions};
use fl_ports::testing::{ScriptedProvider, Turn};

use crate::support::{Port, human, runtime};

const WORDS: &str = "Always use concise answers";

fn says(text: &str) -> Turn {
    vec![
        Ok(ModelEvent::Text {
            delta: text.to_owned(),
        }),
        Ok(ModelEvent::Done {
            reason: StopReason::End,
            response: None,
        }),
    ]
}

fn summary(extra: &str) -> Turn {
    says(&format!(
        "{{\"progress\":\"a\",\"locations\":\"b\",\"instructions\":\"c\",\"nextSteps\":\"d\",\"risks\":\"e\"{extra}}}"
    ))
}

async fn write(writer: &PageWriter, messages: &[Message]) -> String {
    let context = SummarizeContext {
        profile: PROFILE_4,
        target_tokens: 4000,
        signal: Abort::new(),
        archive_messages: messages,
        loaded_tools: None,
        active_page: None,
    };
    writer.write(messages, context, None, None).await.unwrap()
}

type Events = Arc<Mutex<Vec<String>>>;

fn setup(turns: Vec<Turn>) -> (PageWriter, Arc<ScriptedProvider>, Arc<Port>, Events) {
    let provider = ScriptedProvider::new(turns);
    let port = Arc::new(Port::default());
    let events = Events::default();
    let seen = events.clone();
    let writer = PageWriter::new(
        PageWriterOptions {
            provider: provider.clone(),
            max_output_tokens: 2000,
            context_window: 50_000,
            reasoning: None,
            sink: None,
            memory_checkpoint: Some(runtime(port.clone(), Vec::new())),
            on_event: Some(Arc::new(move |event: EventKind| {
                seen.lock().unwrap().push(event.name().to_owned());
            })),
        },
        2,
    );
    (writer, provider, port, events)
}

#[tokio::test]
async fn saves_memory_on_the_summary_request() {
    let candidate = format!(
        ",\"memoryCandidates\":[{{\"key\":\"style/a\",\"kind\":\"preference\",\"summary\":\"s\",\"content\":\"Be brief.\",\"reason\":\"r\",\"priority\":\"normal\",\"expectedRevision\":0,\"evidence\":[{{\"role\":\"user\",\"quote\":\"{WORDS}\"}}]}}]"
    );
    let (writer, provider, port, _) = setup(vec![summary(&candidate)]);
    let text = write(&writer, &[human(WORDS)]).await;
    assert!(
        text.starts_with(
            "Context summary from earlier work (older turns were compacted into page 3)"
        )
    );
    assert_eq!(writer.last().unwrap().source, CompactionSource::Model);
    assert_eq!(port.records.lock().unwrap().len(), 1);
    assert!(
        provider.requests()[0]
            .system
            .contains("\"memoryCandidates\"")
    );
}

#[tokio::test]
async fn stops_asking_after_three_failures_and_retries_without_format() {
    let refused = || vec![Err(Error::invalid("no format").with_status(400))];
    let (writer, provider, _, events) = setup(vec![
        refused(),
        summary(""),
        says("no"),
        says("no"),
        says("no"),
    ]);
    write(&writer, &[human(WORDS)]).await;
    assert!(provider.requests()[1].response_format.is_none());
    for _ in 0..4 {
        write(&writer, &[human(WORDS)]).await;
    }
    assert_eq!(provider.requests().len(), 5);
    assert_eq!(writer.pages(), 7);
    assert!(writer.last().unwrap().fallback);
    let failures = events
        .lock()
        .unwrap()
        .iter()
        .filter(|n| *n == "context.summary.failed")
        .count();
    assert_eq!(failures, 4);
}

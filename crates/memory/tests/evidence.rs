//! What a page keeps when no model writes it, and what goes to the disk.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_context::{PROFILE_4, SummarizeContext, estimate_tokens};
use fl_events::event::CompactionSource;
use fl_events::{Message, UserMessage};
use fl_memory::{PageWriter, PageWriterOptions};
use fl_ports::testing::ScriptedProvider;
use fl_ports::{PageArchive, PageSink};
use serde_json::json;

use crate::support::{calls, human, result};

/// Keeps what is written, or has no room for it.
struct Disk {
    path: PathBuf,
    logs: PathBuf,
    full: bool,
    transcripts: Mutex<Vec<String>>,
}

impl PageSink for Disk {
    fn write(
        &self,
        _: u32,
        _: String,
        transcript: Option<String>,
        _: Abort,
    ) -> BoxFuture<'_, Result<Option<PathBuf>>> {
        self.transcripts.lock().unwrap().extend(transcript);
        let saved = match self.full {
            true => Err(Error::internal("archive disk unavailable")),
            false => Ok(Some(self.path.clone())),
        };
        Box::pin(async { saved })
    }
    fn count(&self) -> BoxFuture<'_, Result<u32>> {
        Box::pin(async { Ok(0) })
    }
    fn logs_dir(&self) -> Option<PathBuf> {
        Some(self.logs.clone())
    }
    fn archive(&self) -> Option<Arc<dyn PageArchive>> {
        None
    }
}

/// A writer whose model never answers.
fn setup(full: bool) -> (PageWriter, Arc<Disk>, Arc<ScriptedProvider>) {
    let disk = Arc::new(Disk {
        path: format!("/tmp/{}page.md", "nested/".repeat(20)).into(),
        logs: format!("/tmp/{}", "outputs/".repeat(20)).into(),
        full,
        transcripts: Mutex::default(),
    });
    let provider = ScriptedProvider::new(Vec::new());
    let options = PageWriterOptions {
        provider: provider.clone(),
        max_output_tokens: 2_000,
        context_window: 30_000,
        reasoning: None,
        sink: Some(disk.clone()),
        memory_checkpoint: None,
        on_event: None,
    };
    (PageWriter::new(options, 0), disk, provider)
}

async fn write(
    writer: &PageWriter,
    messages: &[Message],
    target_tokens: u64,
    archive_messages: &[Message],
) -> Result<String> {
    let context = SummarizeContext {
        profile: PROFILE_4,
        target_tokens,
        signal: Abort::new(),
        archive_messages,
        loaded_tools: None,
        active_page: None,
    };
    writer.write(messages, context, None, None).await
}

fn checked(command: &str, output: &str) -> [Message; 2] {
    let call = calls(&[(command, "bash", json!({ "command": command }))]);
    [call, result(command, "bash", output)]
}

#[tokio::test]
async fn a_small_page_keeps_the_latest_proof_and_where_the_rest_is() {
    let (writer, disk, _) = setup(false);
    let mut messages = vec![human("Keep the API")];
    for index in 0..40 {
        messages.extend(checked(
            &format!("check-{index}"),
            &"older evidence ".repeat(20),
        ));
    }
    messages.extend(checked("final-check", "Latest proof: 42 pass"));
    let text = write(&writer, &messages, 500, &[]).await.unwrap();
    assert!(estimate_tokens(&text, PROFILE_4).tokens <= 500, "{text}");
    for part in [
        "Latest proof: 42 pass",
        "Keep the API",
        &format!("Full page on disk: {}", disk.path.display()),
        &format!("Full tool outputs: {}", disk.logs.display()),
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let kept = writer.last().unwrap().context_summary;
    assert_eq!(kept.latest_request.as_deref(), Some("Keep the API"));
}

#[tokio::test]
async fn what_the_summary_leaves_out_goes_to_the_disk() {
    let (writer, disk, _) = setup(false);
    let detail = [
        human("Implement authentication"),
        calls(&[(
            "a",
            "read",
            json!({ "path": "auth.ts", "detail": "x".repeat(1_000) }),
        )]),
        result(
            "a",
            "read",
            "Asteria callback preserves redirect_to=dashboard",
        ),
    ];
    let text = write(&writer, &detail[..1], 4_000, &detail).await.unwrap();
    assert!(
        !text.contains("Asteria") && text.contains("context search"),
        "{text}"
    );
    let transcript = &disk.transcripts.lock().unwrap()[0];
    assert!(transcript.contains("Asteria callback preserves redirect_to=dashboard"));
    assert!(transcript.contains(&"x".repeat(1_000)));
}

#[tokio::test]
async fn a_page_that_could_not_be_saved_does_not_count() {
    let (writer, ..) = setup(true);
    let error = write(&writer, &[human("Complete page")], 4_000, &[])
        .await
        .unwrap_err();
    assert_eq!(error.message, "archive disk unavailable");
    assert_eq!((writer.pages(), writer.last()), (0, None));
}

#[tokio::test]
async fn four_pages_without_a_model_keep_the_first_result() {
    let (writer, disk, provider) = setup(false);
    let original = "Context summary from earlier work is the document title. Preserve the API.";
    let mut messages = vec![human(original)];
    for phase in 1..=4 {
        messages.extend(checked(
            &format!("check-{phase}"),
            &format!("Phase {phase} passed"),
        ));
        let text = write(&writer, &messages, 4_000, &[]).await.unwrap();
        assert!(
            text.contains("Phase 1 passed") && text.contains(&format!("Phase {phase} passed")),
            "{text}"
        );
        let page = writer.last().unwrap();
        assert_eq!(
            (page.page, page.source),
            (phase, CompactionSource::Deterministic)
        );
        assert_eq!(
            page.context_summary.original_request.as_deref(),
            Some(original)
        );
        let summary = UserMessage {
            content: text,
            context_summary: Some(Box::new(page.context_summary)),
            ..UserMessage::default()
        };
        messages = vec![
            summary.into(),
            human(&format!("Continue phase {}", phase + 1)),
        ];
    }
    let last = writer.last().unwrap();
    assert_eq!(
        last.context_summary.latest_request.as_deref(),
        Some("Continue phase 4")
    );
    assert!(last.markdown.contains("Phase 1 passed"));
    assert_eq!(disk.transcripts.lock().unwrap().len(), 4);
    // After three failures the model is not asked again.
    assert_eq!(provider.requests().len(), 3);
}

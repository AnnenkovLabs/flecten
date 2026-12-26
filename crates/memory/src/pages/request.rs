//! The summary requests: one per chunk, each merging what the one before wrote.

use std::sync::Arc;

use fl_base::markdown::{markdown_code, markdown_data};
use fl_base::{Error, Result, utf16};
use fl_context::SummarizeContext;
use fl_events::Message;
use fl_events::context_summary::SummaryFields;
use fl_events::provider::{ModelEvent, ModelRequest, StructuredOutputFormat};
use fl_ports::ModelProvider;
use futures_util::StreamExt;
use serde_json::Value;

use super::receipts::SummaryReceipts;
use super::render::render_page;
use super::summary::{answer_object, summary_fields};
use super::transcript::{page_transcript, split_summary_chunks};
use super::writer::{PageWriterOptions, summary_output_tokens};

/// The fields, or what was wrong with the answer.
type Answer = std::result::Result<SummaryFields, String>;

pub(super) async fn model_summary(
    options: &PageWriterOptions,
    messages: &[Message],
    context: &SummarizeContext<'_>,
    focus: Option<&str>,
) -> Result<Answer> {
    let output_tokens = summary_output_tokens(
        options.max_output_tokens,
        options.reasoning,
        Some(options.context_window / 2),
    );
    let input_tokens = options
        .context_window
        .saturating_sub(output_tokens + 2000)
        .clamp(2000, 32_000);
    // 3.5 characters a token, with a fifth held back.
    let max_chars = usize::try_from(input_tokens * 14 / 5).unwrap_or(usize::MAX);
    let chunks = split_summary_chunks(messages, max_chars);
    let mut rolling: Option<SummaryFields> = None;
    for (index, chunk) in chunks.iter().enumerate() {
        context.signal.check()?;
        let untrusted = [("Trust", Some("untrusted".to_owned()))];
        let content = match &rolling {
            Some(summary) => {
                let prior = render_page(0, summary, None);
                let room = max_chars.saturating_sub(utf16::len(&prior) + 256).max(1200);
                [
                    markdown_data("Prior partial summary", &untrusted, &prior),
                    markdown_data(
                        "Next conversation segment to merge",
                        &untrusted,
                        &page_transcript(chunk, room),
                    ),
                ]
                .join("\n\n")
            }
            None => markdown_data(
                "Conversation to summarize",
                &untrusted,
                &page_transcript(chunk, max_chars),
            ),
        };
        let last = index + 1 == chunks.len();
        let checkpoint = options.memory_checkpoint.as_ref().filter(|_| last);
        let schema = if checkpoint.is_some() {
            fl_base::schema!("model/page-summary.memory.json")
        } else {
            fl_base::schema!("model/page-summary.json")
        };
        let mut system = format!(
            "{}\n\n# Response schema\n\n{}",
            fl_base::prompt!("page-summary.md", trim),
            markdown_code(schema.trim_end(), "json")
        );
        if let Some(focus) = focus.filter(|focus| !focus.is_empty()) {
            system += &format!("\n\nThe user asked to focus the summary on: {focus}");
        }
        if let Some(memory) = checkpoint {
            system += &format!("\n\n{}", memory.checkpoint_instructions());
        }
        let request = ModelRequest {
            model: options.provider.model().to_owned(),
            system,
            messages: Arc::new(vec![Message::user(content)]),
            max_tokens: output_tokens,
            response_format: Some(StructuredOutputFormat {
                name: "page_summary".to_owned(),
                schema: fl_base::json::parse_as(&schema)?,
                strict: false,
            }),
            reasoning: options.reasoning,
            ..ModelRequest::default()
        };
        let text = receive(options, context, request).await?;
        let mut answer = match answer_object(&text) {
            Ok(answer) => answer,
            Err(reason) => return Ok(Err(reason)),
        };
        let candidates = checkpoint.and_then(|_| answer.remove("memoryCandidates"));
        rolling = match summary_fields(answer) {
            Ok(summary) => Some(summary),
            Err(reason) => return Ok(Err(reason)),
        };
        if let (Some(memory), Some(candidates)) = (checkpoint, candidates) {
            let originals = if context.archive_messages.is_empty() {
                messages
            } else {
                context.archive_messages
            };
            // A failed memory checkpoint must not turn a valid summary into a fallback page.
            if candidates != Value::Array(Vec::new())
                && let Err(error) = memory.capture(candidates, messages, originals).await
            {
                memory.checkpoint_failed(&error);
            }
        }
    }
    Ok(rolling.ok_or_else(|| "summary_schema_invalid".to_owned()))
}

async fn stream(
    provider: &dyn ModelProvider,
    receipts: &mut SummaryReceipts<'_>,
    context: &SummarizeContext<'_>,
    request: ModelRequest,
) -> Result<String> {
    let mut events = provider.stream(request, context.signal.clone(), None);
    let mut text = String::new();
    while let Some(event) = events.next().await {
        match event? {
            ModelEvent::Text { delta } => text += &delta,
            other => receipts.note(other),
        }
    }
    Ok(text)
}

/// One request, repeated without the response format when the provider refuses it.
async fn receive(
    options: &PageWriterOptions,
    context: &SummarizeContext<'_>,
    request: ModelRequest,
) -> Result<String> {
    let provider = &*options.provider;
    let emit = |event| options.emit(event);
    let mut receipts = SummaryReceipts::new(&emit, provider.model());
    let mut answer = stream(provider, &mut receipts, context, request.clone()).await;
    let refused = |error: &Error| matches!(error.status(), Some(400 | 422));
    if answer.as_ref().is_err_and(refused) && !context.signal.is_aborted() {
        let plain = ModelRequest {
            response_format: None,
            ..request
        };
        answer = stream(provider, &mut receipts, context, plain).await;
    }
    if let Err(error) = &answer {
        receipts.failed(error);
    }
    receipts.finish();
    answer
}

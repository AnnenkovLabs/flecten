//! What the model reads as the message that starts a run.

use fl_base::Result;
use fl_base::markdown::markdown_data;
use fl_events::Message;
use fl_events::context_reference::{
    ContextReference, context_reference_block, with_runtime_contexts,
};
use fl_events::difficulty::deliver_difficulty;
use fl_events::event::RunRole;
use fl_ports::SessionOptions;
use fl_prompt::with_attachment_blocks;
use fl_proto::difficulty::Difficulty;
use fl_proto::session_state::ContextKind;

use crate::connector_notice::ConnectorNotices;
use crate::extras::RunExtras;
use crate::media::{
    AttachmentRequest, SessionAttachments, assert_history_media, session_attachments,
};

/// A prompt with everything that goes with it.
pub(crate) struct PreparedInput {
    /// The prompt after a slash command is replaced.
    pub expanded: String,
    pub input: String,
    pub attached: SessionAttachments,
    /// The mode in force for the run.
    pub difficulty: Option<Difficulty>,
}

/// The prompt after what the hooks have to say.
pub(crate) fn prompt_with_hook_context(prompt: &str, contexts: &[String]) -> String {
    let mut parts: Vec<String> = contexts
        .iter()
        .map(|text| {
            let source = Some("configured hook".to_owned());
            markdown_data("Hook context", &[("Source", source)], text)
        })
        .collect();
    parts.push(prompt.to_owned());
    parts.join("\n\n")
}

/// The prompt with its files and references. What the user did in a summary stands last.
pub(crate) fn with_run_context(
    prompt: &str,
    attachments: &[String],
    contexts: &[ContextReference],
) -> String {
    let (interactions, references): (Vec<_>, Vec<_>) = contexts
        .iter()
        .partition(|context| context.kind == ContextKind::SummaryInteraction);
    let mut blocks = attachments.to_vec();
    blocks.extend(references.into_iter().map(context_reference_block));
    let mut parts = vec![with_attachment_blocks(prompt, &blocks)];
    parts.extend(interactions.into_iter().map(context_reference_block));
    parts.join("\n\n")
}

/// The references of a message with what the app has to add, which only a person's message takes.
pub(crate) fn runtime_contexts(
    contexts: &[ContextReference],
    session_id: &str,
    from_person: bool,
    options: &SessionOptions,
) -> Vec<ContextReference> {
    let mut added = Vec::new();
    if from_person {
        added.push(
            options
                .take_summary_context
                .as_ref()
                .and_then(|take| take(session_id)),
        );
        if let Some(take) = &options.take_app_contexts {
            added.extend(take(session_id).into_iter().map(Some));
        }
    }
    with_runtime_contexts(contexts, added)
}

/// Reads and saves everything a message of a run needs.
pub(crate) async fn prepare_session_input(
    prompt: &str,
    session_id: &str,
    history: &[Message],
    attachment_paths: Vec<String>,
    extras: &RunExtras,
    options: &SessionOptions,
    connectors: &ConnectorNotices,
) -> Result<PreparedInput> {
    let expanded = match &options.expand_prompt {
        Some(expand) => expand(prompt.to_owned()).await?,
        None => prompt.to_owned(),
    };
    assert_history_media(history, options)?;
    let attached = session_attachments(
        AttachmentRequest {
            paths: attachment_paths,
            snapshot: extras.attachment_snapshot.clone(),
            strict: false,
            inline_source: extras
                .inline_images
                .clone()
                .map(|images| (prompt.to_owned(), images)),
        },
        session_id,
        options,
    )
    .await?;
    let from_person = !extras.internal
        && !extras.resumed
        && !extras.continuation
        && options.role != Some(RunRole::Worker);
    let contexts = runtime_contexts(&extras.contexts, session_id, from_person, options);
    let delivered = deliver_difficulty(extras.difficulty, history, options.role);
    let (difficulty, note) = delivered.map_or((None, None), |delivered| {
        (Some(delivered.difficulty), delivered.note)
    });
    let notice = (!extras.summary_wake)
        .then(|| connectors.notice(options, session_id))
        .flatten();
    let task = with_run_context(&expanded, &attached.blocks, &contexts);
    let parts: Vec<String> = [Some(task), note, notice]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    Ok(PreparedInput {
        expanded,
        input: parts.join("\n\n"),
        attached,
        difficulty,
    })
}

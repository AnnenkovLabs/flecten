//! The other models of a run: the one that translates and the one that describes pictures.

use std::sync::Arc;

use fl_agent_context::ChatHistory;
use fl_base::json::stringify;
use fl_base::{Error, Result, codes};
use fl_context::{PROFILE_4, estimate_tokens, prefix_hash};
use fl_events::event::UsagePurpose;
use fl_events::message_time::{MessageTime, with_time};
use fl_events::prompt_stamp::{PromptPart, PromptStamp};
use fl_events::provider::ToolSchema;
use fl_events::vision::VisionUsage;
use fl_events::{Event, EventKind};
use fl_ports::{
    InspectImage, LanguageStart, PromptTextPart, SessionLanguage, SessionOptions, StartLanguage,
};
use fl_prompt::prompt_version;
use fl_proto::vision::accepts_images;

use crate::Emit;
use crate::active_run::{ActiveRun, SideReceipt};

/// Starts the translation of a run, when the user reads another language than English.
pub(crate) fn run_language(
    start: &StartLanguage,
    options: &SessionOptions,
    run: &Arc<ActiveRun>,
    emit: &Emit,
) -> Option<Arc<dyn SessionLanguage>> {
    let selected = options.language.clone()?;
    let on_usage = {
        let (run, emit, selected) = (run.clone(), emit.clone(), selected.clone());
        Arc::new(move |receipt: fl_ports::TranslationUsage| {
            run.charge(
                SideReceipt {
                    purpose: UsagePurpose::Translation,
                    provider: selected.provider_id.clone(),
                    model: selected.client.model().to_owned(),
                    usage: receipt.reported.then_some(receipt.usage),
                    price: selected.price.clone(),
                    duration_ms: receipt.duration_ms as f64,
                },
                &emit,
            );
        })
    };
    let on_failure = {
        let (session_id, emit) = (run.session_id.clone(), emit.clone());
        Arc::new(move || {
            emit(Event::new(
                &session_id,
                EventKind::TranslationFailed {
                    message: "Could not translate reply. Showing English original; check your translation model in Settings.".to_owned(),
                },
            ));
        })
    };
    Some(start(LanguageStart {
        options: selected,
        signal: run.controller.clone(),
        on_usage,
        on_failure,
    }))
}

/// What the model gets as its first message and as its system prompt.
pub(crate) struct ModelInput {
    pub input: String,
    pub system: Arc<str>,
    pub system_parts: Option<Arc<Vec<PromptTextPart>>>,
}

/// The first message of a run and what its translation needs.
pub(crate) struct InputToTranslate<'a> {
    pub prompt: &'a str,
    /// The prompt with what the harness put around it.
    pub input: &'a str,
    pub time: &'a MessageTime,
    pub history: &'a ChatHistory,
    pub options: &'a SessionOptions,
    pub session_id: &'a str,
    pub resumed: bool,
}

/// The message with its time, and the system prompt, both in the language of the model.
pub(crate) async fn translated_input(
    language: Option<&dyn SessionLanguage>,
    first: InputToTranslate<'_>,
    emit: &Emit,
) -> Result<ModelInput> {
    let InputToTranslate {
        prompt,
        input,
        time,
        history,
        options,
        session_id,
        resumed,
    } = first;
    let Some(language) = language else {
        return Ok(ModelInput {
            input: with_time(input, Some(&time.note)),
            system: options.system.clone(),
            system_parts: options.system_parts.clone(),
        });
    };
    let translated = prepare_history(language, prompt, input, history, resumed).await?;
    let input = with_time(&translated, Some(&time.note));
    let parts = options.system_parts.as_deref().map(Vec::as_slice);
    let system = language.system(&options.system, parts).await?;
    let stamp = options.prompt_stamp.as_deref().map(|original| {
        Box::new(translated_stamp(
            &system.text,
            original,
            &options.tools.static_specs(),
        ))
    });
    emit(Event::new(
        session_id,
        EventKind::InputTranslated {
            input: input.clone(),
            language: language.language(),
            system: stamp,
        },
    ));
    Ok(ModelInput {
        input,
        system: system.text.into(),
        system_parts: Some(Arc::new(system.parts)),
    })
}

/// `SessionLanguage::prepare` over the conversation of a session.
pub(crate) async fn prepare_history(
    language: &dyn SessionLanguage,
    prompt: &str,
    input: &str,
    history: &ChatHistory,
    resumed: bool,
) -> Result<String> {
    let mut messages = history.messages().to_vec();
    let translated = language
        .prepare(prompt, input, &mut messages, resumed)
        .await?;
    if messages != **history.messages() {
        history.replace(messages);
    }
    Ok(translated)
}

/// The stamp of the prompt the model really got.
fn translated_stamp(system: &str, original: &PromptStamp, tools: &[ToolSchema]) -> PromptStamp {
    let tools =
        serde_json::to_value(tools).map_or_else(|_| String::new(), |tools| stringify(&tools));
    let tokens =
        estimate_tokens(system, PROFILE_4).tokens + estimate_tokens(&tools, PROFILE_4).tokens;
    PromptStamp {
        version: prompt_version(system),
        hash: prefix_hash(system, &tools),
        tokens,
        over_budget: tokens > original.max_tokens,
        parts: vec![PromptPart {
            id: "translated-system".to_owned(),
            tokens,
            trimmed: false,
            omitted: false,
        }],
        ..original.clone()
    }
}

/// How tools let a picture be described; `None` when the model of the chat sees pictures itself.
pub(crate) fn run_vision(
    options: &Arc<SessionOptions>,
    run: &Arc<ActiveRun>,
    emit: &Emit,
) -> Option<InspectImage> {
    if accepts_images(options.modalities.as_deref().map(Vec::as_slice)) {
        return None;
    }
    let (options, run, emit) = (options.clone(), run.clone(), emit.clone());
    Some(Arc::new(move |image, focus, signal| {
        let Some(vision) = &options.vision else {
            return Box::pin(async {
                Err(Error::new(
                    codes::INVALID_INPUT,
                    "Image description is unavailable. Configure a vision model in Settings.",
                ))
            });
        };
        let (run, emit) = (run.clone(), emit.clone());
        let on_usage = move |receipt: VisionUsage| {
            run.charge(
                SideReceipt {
                    purpose: UsagePurpose::Vision,
                    provider: receipt.provider,
                    model: receipt.model,
                    usage: receipt.reported.then_some(receipt.usage),
                    price: receipt.price,
                    duration_ms: receipt.duration_ms,
                },
                &emit,
            );
        };
        vision.describe(image, focus, signal, Arc::new(on_usage))
    }))
}

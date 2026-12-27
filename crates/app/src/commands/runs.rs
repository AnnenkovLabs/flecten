//! Messages of the user: a run, a message for later and one for the running turn.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::context_reference::{ContextReference, check_context_references};
use fl_events::message_time::Surface;
use fl_events::queue::QueueItemMode;
use fl_events::{Command, RoutedCommand};
use fl_ports::CommandInput;
use fl_proto::actor::Actor;
use fl_proto::inline_images::{InlineImage, MAX_INLINE_IMAGES};
use fl_proto_services::lines::{LinesDevice, LinesInput, LinesMessageOrigin, LinesTaskMode};
use serde_json::{Value, json};

use super::chats::reasoning;
use super::project_state::json_of;
use super::{Commands, RunContext, Runtime, field, messages};

/// What a message brings besides its text.
struct Media {
    attachments: Vec<String>,
    contexts: Vec<ContextReference>,
    inline_images: Vec<InlineImage>,
    voice_share: Option<u8>,
    surface: Option<Surface>,
}

impl Media {
    fn read(input: &CommandInput) -> Result<Self> {
        let contexts: Vec<ContextReference> = field(input, "contexts")?.unwrap_or_default();
        check_context_references(&contexts, "contexts")?;
        let inline_images: Vec<InlineImage> = field(input, "inlineImages")?.unwrap_or_default();
        if inline_images.len() > MAX_INLINE_IMAGES {
            return Err(Error::invalid(format!(
                "inlineImages: at most {MAX_INLINE_IMAGES} images"
            )));
        }
        let voice_share: Option<u8> = field(input, "voiceShare")?;
        if voice_share.is_some_and(|share| share > 100) {
            return Err(Error::invalid("voiceShare: must be between 0 and 100"));
        }
        Ok(Self {
            attachments: input.strings("attachments"),
            contexts,
            inline_images,
            voice_share,
            surface: field(input, "surface")?,
        })
    }
}

fn some<T>(list: Vec<T>) -> Option<Vec<T>> {
    (!list.is_empty()).then_some(list)
}

/// Where a message to a line came from; the window sends nothing.
fn origin(input: &CommandInput) -> Result<LinesMessageOrigin> {
    match input.get("origin") {
        Some(origin) => Ok(LinesMessageOrigin::parse(origin.clone())?),
        None => Ok(LinesMessageOrigin {
            device: LinesDevice::Desktop,
            input: LinesInput::Text,
            voice_share: None,
            channel: None,
            react_to: None,
        }),
    }
}

async fn leave(rt: Arc<Runtime>, input: CommandInput, mode: QueueItemMode) -> Result<Value> {
    let media = Media::read(&input)?;
    let id = input.optional_id("id")?.map(str::to_owned);
    if let Some(home) = &rt.app.lines {
        let line = home.runtime.by_session(input.optional_id("sessionId")?)?;
        let run = RunCommand {
            prompt: input.text("text")?.to_owned(),
            attachments: Some(media.attachments),
            contexts: Some(media.contexts),
            inline_images: Some(media.inline_images),
            voice_share: media.voice_share,
            surface: media.surface,
            ..RunCommand::default()
        };
        home.runtime
            .background(line.person(run, origin(&input)?, None));
        let status = RoutedCommand {
            session_id: Some(line.session_id.clone()),
            command: Command::Status,
        };
        let state = json_of(rt.app.pool.send(status).await?);
        return Ok(json!({ "result": {}, "state": state }));
    }
    // A line writes its own words; they carry nothing of the person's.
    let by_line = input.get("origin").and_then(Value::as_str) == Some("lines");
    let command = QueueAdd {
        text: input.text("text")?.to_owned(),
        mode: Some(mode),
        actor: by_line.then_some(Actor::Agent),
        voice_share: media.voice_share,
        surface: media.surface,
        attachments: some(media.attachments),
        contexts: some(media.contexts),
        inline_images: some(media.inline_images),
        id,
        ..QueueAdd::default()
    };
    messages::send(&rt, &input, Command::QueueAdd(Box::new(command))).await
}

/// The run a command asks for, on its way. What fails later comes to the listener of runs.
fn start(
    rt: &Runtime,
    input: &CommandInput,
    context: &RunContext,
) -> Result<BoxFuture<'static, Result<()>>> {
    let prompt = input.text("prompt")?.to_owned();
    let reasoning = reasoning(input)?;
    let difficulty = field(input, "difficulty")?;
    let media = Media::read(input)?;
    let mut run = RunCommand {
        prompt,
        reasoning,
        difficulty,
        voice_share: media.voice_share,
        surface: media.surface,
        session_id: context.session_id.clone(),
        client_id: context.client_id.clone(),
        resumed: input.flag("resumed")?,
        continuation: input.flag("continuation")?,
        background: input.flag("background")?,
        attachments: some(media.attachments),
        contexts: some(media.contexts),
        inline_images: some(media.inline_images),
        ..RunCommand::default()
    };
    if let Some(home) = &rt.app.lines {
        let line = home.runtime.by_session(context.session_id.as_deref())?;
        return Ok(line.person(run, origin(input)?, None));
    }
    if let Some(id) = &context.session_id
        && input.get("origin").and_then(Value::as_str) == Some("lines")
    {
        let mode = field(input, "mode")?.unwrap_or(LinesTaskMode::Standard);
        rt.app.origins.delegate(id, mode);
    }
    let is_new_message = !run.resumed && !run.continuation;
    let peers = rt.peers.clone().filter(|_| is_new_message);
    let pool = rt.app.pool.clone();
    Ok(Box::pin(async move {
        // A note on the chats working alongside travels with the message.
        if let Some(peers) = peers {
            let contexts = run.contexts.take().unwrap_or_default();
            let chat = run.session_id.clone();
            run.contexts = some(peers.alongside(chat.as_deref(), contexts).await);
        }
        let command = RoutedCommand {
            session_id: run.session_id.clone(),
            command: Command::Run(Box::new(run)),
        };
        pool.send(command).await.map(drop)
    }))
}

pub(super) fn add(commands: &mut Commands) {
    commands.on("steer", |rt, input| leave(rt, input, QueueItemMode::Steer));
    commands.on("queue.add", |rt, input| {
        leave(rt, input, QueueItemMode::Queue)
    });
    commands.on("run", |rt, input| async move {
        let owned = |key| -> Result<_> { Ok(input.optional_id(key)?.map(str::to_owned)) };
        let context = RunContext {
            session_id: owned("sessionId")?,
            client_id: owned("clientId")?,
        };
        let failed = rt.run_failed.clone();
        match start(&rt, &input, &context) {
            Ok(work) => {
                fl_base::task::spawn(
                    "run",
                    Box::pin(async move {
                        if let Err(error) = work.await {
                            failed(error, context);
                        }
                    }),
                );
            }
            // The caller of a request gets the one refusal as its answer. Everybody else has to see
            // the same tagged failure as for a run that failed later.
            Err(error) => {
                let is_named = context.session_id.is_some() || context.client_id.is_some();
                if input.request_id().is_some() || !is_named {
                    return Err(error);
                }
                failed(error, context);
            }
        }
        Ok(Value::Null)
    });
}

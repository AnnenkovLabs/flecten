//! A `think` in the chat completions format as a request to a model.

use std::collections::HashMap;
use std::sync::Arc;

use fl_base::{Error, Result};
use fl_config::{HarnessConfig, max_output_tokens};
use fl_events::provider::{ModelRequest, ToolSchema};
use fl_events::{AssistantMessage, ImagePart, Message, ToolCall, ToolMessage, UserMessage};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto_services::flamewake::{
    FlamewakeContent, FlamewakeMessage, FlamewakePart, FlamewakeTool,
};

pub(super) struct Think {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub messages: Vec<FlamewakeMessage>,
    pub tools: Vec<FlamewakeTool>,
    pub effort: String,
    pub max_tokens: u64,
}

/// The parts of a user turn: text after an image starts a turn of its own.
fn user_messages(parts: &[FlamewakePart]) -> Result<Vec<Message>> {
    let mut messages = Vec::new();
    let mut content: Option<String> = None;
    let mut images: Vec<ImagePart> = Vec::new();
    let turn = |content: String, images: Vec<ImagePart>| {
        Message::from(UserMessage {
            content,
            images: Some(images),
            ..UserMessage::default()
        })
    };
    for part in parts {
        match part {
            FlamewakePart::ImageUrl { image_url } => {
                images.push(image(&image_url.url)?);
            }
            FlamewakePart::Text { text } => match &mut content {
                Some(said) if images.is_empty() => {
                    said.push('\n');
                    said.push_str(text);
                }
                Some(said) => {
                    let said = std::mem::replace(said, text.clone());
                    messages.push(turn(said, std::mem::take(&mut images)));
                }
                None => content = Some(text.clone()),
            },
        }
    }
    messages.push(turn(content.unwrap_or_default(), images));
    Ok(messages)
}

fn image(url: &str) -> Result<ImagePart> {
    let parts = url.strip_prefix("data:").and_then(|rest| {
        let (header, data) = rest.split_once(',')?;
        let mut header = header.split(';');
        let media = header.next().filter(|media| !media.is_empty())?;
        (header.next() == Some("base64")).then(|| (media, data.split(',').next().unwrap_or(data)))
    });
    let Some((media, data)) = parts else {
        return Err(Error::invalid("Expected a base64 image data URL."));
    };
    Ok(ImagePart {
        media_type: media.to_owned(),
        data: data.into(),
        inline: None,
        path: None,
        name: None,
        estimated_tokens: None,
        at_seconds: None,
    })
}

pub(super) fn request(tell: &Think, config: &HarnessConfig) -> Result<ModelRequest> {
    let mut system = Vec::new();
    let mut messages = Vec::new();
    let mut names = HashMap::new();
    for message in &tell.messages {
        match message {
            FlamewakeMessage::System { content } => system.push(content.clone()),
            FlamewakeMessage::Assistant {
                content,
                tool_calls,
            } => {
                let mut calls = Vec::new();
                for call in tool_calls {
                    names.insert(call.id.clone(), call.function.name.clone());
                    calls.push(ToolCall {
                        id: call.id.clone(),
                        name: call.function.name.clone(),
                        args: fl_base::json::parse(&call.function.arguments)?,
                        extra_content: None,
                    });
                }
                messages.push(Message::Assistant(AssistantMessage {
                    content: content.clone(),
                    tool_calls: calls,
                    ..AssistantMessage::default()
                }));
            }
            FlamewakeMessage::Tool {
                tool_call_id,
                content,
            } => messages.push(Message::Tool(ToolMessage {
                tool_call_id: tool_call_id.clone(),
                name: names.get(tool_call_id).cloned().unwrap_or_default(),
                content: content.clone(),
                ..ToolMessage::default()
            })),
            FlamewakeMessage::User { content } => match content {
                FlamewakeContent::Text(text) => messages.push(Message::user(text.clone())),
                FlamewakeContent::Parts(parts) => messages.extend(user_messages(parts)?),
            },
        }
    }
    let tools = tell
        .tools
        .iter()
        .map(|tool| ToolSchema {
            name: tool.function.name.clone(),
            description: tool.function.description.clone(),
            parameters: tool.function.parameters.clone().into(),
            defer_loading: None,
        })
        .collect::<Vec<_>>();
    Ok(ModelRequest {
        model: tell.model.clone(),
        system: system.join("\n\n"),
        messages: Arc::new(messages),
        tools: Arc::new(tools),
        max_tokens: tell.max_tokens.min(max_output_tokens(config)),
        reasoning: ReasoningEffort::from_name(&tell.effort),
        ..ModelRequest::default()
    })
}

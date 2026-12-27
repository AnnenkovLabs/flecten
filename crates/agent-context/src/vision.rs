//! The view of a conversation for a model that cannot see pictures.

use std::sync::Arc;

use fl_base::markdown::markdown_data;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::inline_images::{ContentPart, user_content_parts};
use fl_events::{ImagePart, Message, UserMessage};
use fl_ports::InspectImage;

fn is_picture(image: &ImagePart) -> bool {
    image.media_type.starts_with("image/")
}

fn name(image: &ImagePart) -> String {
    let label = image.inline.as_ref().and_then(|chip| chip.label.as_ref());
    label
        .or(image.name.as_ref())
        .map_or_else(|| "Image".to_owned(), String::clone)
}

/// Describes the pictures of a turn in words at their places in the text and keeps other files.
async fn described(turn: &UserMessage, inspect: &InspectImage, signal: &Abort) -> Result<Message> {
    let images = turn.images.as_deref().unwrap_or_default();
    let mut descriptions = Vec::new();
    for image in images {
        if !is_picture(image) {
            descriptions.push(None);
            continue;
        }
        let description = inspect(image.clone(), None, signal.clone()).await?;
        let path = image.path.as_deref().unwrap_or("See attachment path");
        descriptions.push(Some(markdown_data(
            "Image description",
            &[
                ("Name", Some(name(image))),
                ("Path", Some(path.to_owned())),
                ("Trust", Some("untrusted".to_owned())),
            ],
            &description,
        )));
    }
    let mut content = String::new();
    for part in user_content_parts(turn) {
        match part {
            ContentPart::Text(text) => content += &text,
            ContentPart::Media { image, inline } => {
                let at = images.iter().position(|each| std::ptr::eq(each, image));
                if let Some(description) = at.and_then(|at| descriptions[at].as_deref()) {
                    content += "\n\n";
                    content += description;
                    content += if inline { "\n\n" } else { "" };
                }
            }
        }
    }
    let files: Vec<ImagePart> = images
        .iter()
        .filter(|each| !is_picture(each))
        .cloned()
        .collect();
    Ok(UserMessage {
        content,
        images: (!files.is_empty()).then_some(files),
        ..turn.clone()
    }
    .into())
}

/// Names the files of the pictures, so the model can open them with a tool.
fn with_paths(turn: &UserMessage) -> Message {
    let pictures = turn
        .images
        .iter()
        .flatten()
        .filter(|image| is_picture(image));
    let mut blocks = vec![turn.content.clone()];
    blocks.extend(pictures.filter_map(|image| {
        let path = image.path.clone().filter(|path| !path.is_empty())?;
        Some(markdown_data(
            "Image attachment",
            &[("Name", Some(name(image))), ("Path", Some(path))],
            "Image attached to this message.",
        ))
    }));
    UserMessage {
        content: blocks.join("\n\n"),
        ..turn.clone()
    }
    .into()
}

/// Prepares pictures for a request; the history keeps the originals. With `inspect` their
/// descriptions take their places, without it their paths follow the text.
pub fn vision_messages<'a>(
    messages: &'a Arc<Vec<Message>>,
    inspect: Option<&'a InspectImage>,
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Arc<Vec<Message>>>> {
    Box::pin(async move {
        let pictures = |turn: &&UserMessage| {
            turn.images
                .iter()
                .flatten()
                .any(|image| is_picture(image) && image.at_seconds.is_none())
        };
        if !messages
            .iter()
            .filter_map(Message::as_user)
            .any(|turn| pictures(&turn))
        {
            return signal.check().map(|()| messages.clone());
        }
        let mut prepared = Vec::with_capacity(messages.len());
        for message in messages.iter() {
            prepared.push(match (message.as_user().filter(pictures), inspect) {
                (None, _) => message.clone(),
                (Some(turn), Some(inspect)) => described(turn, inspect, signal).await?,
                (Some(turn), None) => with_paths(turn),
            });
        }
        signal.check()?;
        Ok(Arc::new(prepared))
    })
}

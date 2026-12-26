//! Images on the way to a model that cannot see.

use std::sync::Arc;

use fl_events::message::{ImagePart, Message};
use fl_events::provider::ModelRequest;

fn is_image(part: &ImagePart) -> bool {
    part.media_type.starts_with("image/")
}

pub(super) fn has_images(request: &ModelRequest) -> bool {
    request.messages.iter().any(|message| match message {
        Message::User(user) => user.images.iter().flatten().any(is_image),
        _ => false,
    })
}

/// Puts a note in the place of every image. Documents and recordings stay.
pub(super) fn strip_images(request: &mut ModelRequest) {
    let model = &request.model;
    let messages = request
        .messages
        .iter()
        .map(|message| strip_message(message, model))
        .collect();
    request.messages = Arc::new(messages);
}

fn strip_message(message: &Message, model: &str) -> Message {
    let mut message = message.clone();
    let Message::User(user) = &mut message else {
        return message;
    };
    let (images, kept): (Vec<_>, Vec<_>) = user
        .images
        .take()
        .unwrap_or_default()
        .into_iter()
        .partition(is_image);
    user.images = (!kept.is_empty()).then_some(kept);
    for image in images {
        let label = image.name.as_deref().unwrap_or("image");
        let path = image
            .path
            .map(|path| format!(" (path: {path})"))
            .unwrap_or_default();
        if !user.content.is_empty() {
            user.content.push_str("\n\n");
        }
        user.content.push_str(&format!(
            "[Image \"{label}\" omitted: fallback model \"{model}\" does not support image input{path}]"
        ));
    }
    message
}

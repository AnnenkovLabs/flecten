//! Screenshots Twin opens. They stay with its session, never among the files of a chat.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::hash::sha256_hex;
use fl_base::{Error, Result};
use fl_events::ImagePart;
use fl_events::attachment::{AttachmentMediaType, AttachmentReference};
use fl_ports::{LoadSessionMedia, SaveSessionMedia};

type Stored = Arc<Mutex<HashMap<String, ImagePart>>>;

fn keep(stored: &Stored, part: ImagePart) -> Result<AttachmentReference> {
    let bytes = STANDARD
        .decode(part.data.as_bytes())
        .map_err(|error| Error::invalid(format!("The image is not Base64: {error}")))?;
    let media_type = AttachmentMediaType::from_name(&part.media_type)
        .ok_or_else(|| Error::invalid(format!("Unsupported image type: {}", part.media_type)))?;
    let reference = AttachmentReference {
        id: sha256_hex(&bytes),
        media_type,
        bytes: bytes.len() as u64,
        inline: None,
        name: part.name.clone(),
        at_seconds: part.at_seconds,
        estimated_tokens: part.estimated_tokens,
    };
    let mut stored = stored.lock().unwrap_or_else(PoisonError::into_inner);
    stored.insert(reference.id.clone(), part);
    Ok(reference)
}

/// Keeps the pictures of one session in memory, by their content.
pub(crate) fn media_store() -> (SaveSessionMedia, LoadSessionMedia) {
    let stored = Stored::default();
    let saved = stored.clone();
    let save: SaveSessionMedia = Arc::new(move |_, parts, _| {
        let references = parts.into_iter().map(|part| keep(&saved, part)).collect();
        Box::pin(std::future::ready(references))
    });
    let load: LoadSessionMedia = Arc::new(move |_, references| {
        let stored = stored.lock().unwrap_or_else(PoisonError::into_inner);
        let parts = references
            .iter()
            .filter_map(|one| stored.get(&one.id).cloned())
            .collect();
        Box::pin(std::future::ready(Ok(parts)))
    });
    (save, load)
}

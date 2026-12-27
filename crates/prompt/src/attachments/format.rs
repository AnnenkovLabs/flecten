//! Which files are media, which the model takes and how a text block reads.

use std::path::Path;

use fl_base::markdown::markdown_data;

use super::AttachmentOptions;

pub(super) fn media_type(path: &Path) -> Option<&'static str> {
    fl_events::media::recording_type(path).or_else(|| {
        Some(
            match crate::scan::extension(&path.to_string_lossy())?.as_str() {
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "webp" => "image/webp",
                "gif" => "image/gif",
                "avif" => "image/avif",
                "pdf" => "application/pdf",
                _ => return None,
            },
        )
    })
}

pub(super) fn accepts(options: &AttachmentOptions, media: &str) -> bool {
    let has = |name: &str| {
        options
            .modalities
            .as_ref()
            .is_some_and(|known| known.iter().any(|one| one == name))
    };
    if media == "application/pdf" {
        return has("pdf");
    }
    if media.starts_with("audio/") {
        return has("audio")
            && options
                .audio_types
                .as_ref()
                .is_none_or(|types| types.iter().any(|t| t == media));
    }
    options.modalities.as_ref().is_none_or(Vec::is_empty) || has("image")
}

pub(super) fn block(path: &str, kind: &str, body: &str, extra: Option<(&str, u64)>) -> String {
    let mut fields = vec![
        ("Path", Some(path.to_owned())),
        ("Kind", Some(kind.to_owned())),
        ("Trust", Some("untrusted".to_owned())),
    ];
    fields.extend(extra.map(|(name, value)| (name, Some(value.to_string()))));
    markdown_data("Attachment", &fields, body)
}

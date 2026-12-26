//! Images that stand inside the text of a message, at the chip the user typed them as.

use std::collections::HashSet;

use fl_base::strings::is_space;
use fl_base::utf16;
use fl_proto::inline_images::InlineImage;

use crate::message::{ImagePart, UserMessage};

/// The chip of the image at `path`, when the text really has it there. A position cannot grant file
/// access: only a separately loaded image may own a chip.
pub fn inline_image_for(text: &str, chips: &[InlineImage], path: &str) -> Option<InlineImage> {
    let token = format!("@{path}");
    chips
        .iter()
        .filter(|chip| chip.path == path)
        .find_map(|chip| {
            let start = utf16::byte_index(text, usize::try_from(chip.start).ok()?);
            let rest = text[start..].strip_prefix(&token)?;
            // Chips can touch punctuation or another chip. The real boundary is kept, not a guessed
            // file extension.
            let adjacent = rest
                .chars()
                .next()
                .filter(|next| !is_space(*next))
                .map(String::from);
            Some(InlineImage {
                adjacent: adjacent.or_else(|| chip.adjacent.clone()),
                ..chip.clone()
            })
        })
}

/// Whether the chip may end where `rest` begins: a longer path is another file.
fn ends_here(rest: &str, chip: &InlineImage) -> bool {
    let Some(next) = rest.chars().next().filter(|next| !is_space(*next)) else {
        return true;
    };
    match chip.adjacent.as_deref() {
        // Older journals kept half of a surrogate pair, which reads as U+FFFD.
        Some("\u{fffd}") => next.len_utf16() == 2 || next == '\u{fffd}',
        Some(adjacent) => adjacent.chars().eq([next]),
        None => false,
    }
}

/// Where the chip stands in `content`, in bytes. A hook, a translation or an edit can shift it: then
/// its exact token is looked up, and an ambiguous or removed one gives nothing. Files are never
/// guessed from prose.
fn position(content: &str, chip: &InlineImage) -> Option<usize> {
    let token = format!("@{}", chip.path);
    let fits = |at: usize| {
        content[at..]
            .strip_prefix(&token)
            .is_some_and(|rest| ends_here(rest, chip))
    };
    let start = utf16::byte_index(content, usize::try_from(chip.start).ok()?);
    if fits(start) {
        return Some(start);
    }
    let mut places = content
        .match_indices('@')
        .map(|(at, _)| at)
        .filter(|at| fits(*at));
    let place = places.next()?;
    places.next().is_none().then_some(place)
}

/// A piece of a user message in the order a provider gets it.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentPart<'a> {
    Text(String),
    /// `inline` when the image stands at its chip, not after the text.
    Media {
        image: &'a ImagePart,
        inline: bool,
    },
}

/// One ordering rule for native provider parts and the text-only vision view.
pub fn user_content_parts(message: &UserMessage) -> Vec<ContentPart<'_>> {
    let content = message.content.as_str();
    let images = message.images.as_deref().unwrap_or_default();
    let mut anchors: Vec<(usize, usize, &InlineImage)> = images
        .iter()
        .enumerate()
        .filter(|(_, image)| image.media_type.starts_with("image/"))
        .filter_map(|(index, image)| {
            let chip = image.inline.as_ref()?;
            Some((position(content, chip)?, index, chip))
        })
        .collect();
    anchors.sort_by_key(|(start, ..)| *start);
    let mut parts = Vec::new();
    let mut placed = HashSet::new();
    let mut cursor = 0;
    for (start, index, chip) in anchors {
        if start < cursor {
            continue;
        }
        let mut text = content[cursor..start].to_owned();
        if let Some(label) = chip.label.as_deref().filter(|label| !label.is_empty()) {
            text.push_str(label);
            text.push(':');
        }
        if !text.is_empty() {
            parts.push(ContentPart::Text(text));
        }
        parts.push(ContentPart::Media {
            image: &images[index],
            inline: true,
        });
        placed.insert(index);
        cursor = start + 1 + chip.path.len();
    }
    if cursor < content.len() || images.is_empty() {
        parts.push(ContentPart::Text(content[cursor..].to_owned()));
    }
    let rest = images
        .iter()
        .enumerate()
        .filter(|(index, _)| !placed.contains(index));
    parts.extend(rest.map(|(_, image)| ContentPart::Media {
        image,
        inline: false,
    }));
    parts
}

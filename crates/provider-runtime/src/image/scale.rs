//! Fits the pictures of a request to the provider. The session keeps its originals; smaller
//! copies are cached by content and target.

use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use fl_base::hash::sha256_hex;
use fl_base::{Error, Result};
use fl_config::Protocol;
use fl_events::attachment::max_attachment_bytes;
use fl_events::image::{base64, image_media_type};
use fl_events::media::image_dimensions;
use fl_events::provider::ModelRequest;
use fl_events::{ImagePart, Message, UserMessage};
use indexmap::IndexMap;

use super::codec::{jpeg_exif_orientation, resize_encoded_image};
use super::sizing::{estimate_image_tokens, is_claude, target_image_size};

/// Anthropic and Bedrock take 5 MB of Base64, about 3.75 MB of bytes.
const ANTHROPIC_MAX_RAW_BYTES: usize = 3_750_000;
/// More than this is refused by gateways with a 413.
const DEFAULT_MAX_RAW_BYTES: usize = 5 * 1024 * 1024;
/// Long sessions never reach the limit of 20 images of a gateway.
pub const MAX_INLINE_IMAGES: usize = 16;
const CACHE_LIMIT: usize = 64;

const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

fn decode(data: &str) -> Option<Vec<u8>> {
    if data.bytes().any(|byte| byte.is_ascii_whitespace()) {
        let packed: String = data.split_ascii_whitespace().collect();
        return LENIENT.decode(packed).ok();
    }
    LENIENT.decode(data).ok()
}

#[derive(Clone)]
struct Scaled {
    data: Arc<str>,
    media_type: &'static str,
    estimated_tokens: u64,
}

/// Oldest use first.
static CACHE: LazyLock<Mutex<IndexMap<String, Scaled>>> = LazyLock::new(Mutex::default);

fn cache_get(key: &str) -> Option<Scaled> {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let (key, hit) = cache.shift_remove_entry(key)?;
    cache.insert(key, hit.clone());
    Some(hit)
}

fn cache_set(key: String, value: Scaled) {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if cache.len() >= CACHE_LIMIT {
        cache.shift_remove_index(0);
    }
    cache.insert(key, value);
}

/// Whether pictures for this route follow the rules of Claude.
pub fn is_anthropic_image_target(protocol: Protocol, model_id: &str) -> bool {
    protocol == Protocol::AnthropicMessages || is_claude(model_id)
}

/// The most bytes of one picture the route accepts.
pub fn max_image_raw_bytes(protocol: Protocol, model_id: &str) -> usize {
    if is_anthropic_image_target(protocol, model_id) {
        ANTHROPIC_MAX_RAW_BYTES
    } else {
        DEFAULT_MAX_RAW_BYTES
    }
}

/// A PNG or JPEG part at the size and byte limit of the provider, upright and with its true
/// media type. Nothing when the part is fine as it is.
fn scaled_part(
    part: &ImagePart,
    protocol: Protocol,
    model_id: &str,
    max_bytes: usize,
) -> Option<ImagePart> {
    if !part.media_type.starts_with("image/") {
        return None;
    }
    let bytes = decode(&part.data)?;
    let actual = image_media_type(&bytes)
        .unwrap_or(&part.media_type)
        .to_owned();
    let corrected = (actual != part.media_type).then(|| ImagePart {
        media_type: actual.clone(),
        ..part.clone()
    });
    if actual != "image/png" && actual != "image/jpeg" {
        return corrected;
    }
    let Some((raw_width, raw_height)) = image_dimensions(&bytes, &actual) else {
        return corrected;
    };
    let orientation = if actual == "image/jpeg" {
        jpeg_exif_orientation(&bytes)
    } else {
        1
    };
    let (width, height) = if orientation >= 5 {
        (raw_height, raw_width)
    } else {
        (raw_width, raw_height)
    };
    let target = target_image_size(width, height, protocol, model_id);
    if target.width >= width
        && target.height >= height
        && orientation <= 1
        && bytes.len() <= max_bytes
    {
        return corrected;
    }
    let suffix = format!(
        ":{actual}:{}:{}x{}:{max_bytes}",
        target.profile.as_str(),
        target.width,
        target.height
    );
    let key = sha256_hex(&[bytes.as_slice(), suffix.as_bytes()].concat());
    let apply = |scaled: Scaled| ImagePart {
        data: scaled.data,
        media_type: scaled.media_type.to_owned(),
        at_seconds: part.at_seconds,
        estimated_tokens: Some(scaled.estimated_tokens),
        ..part.clone()
    };
    if let Some(cached) = cache_get(&key) {
        return Some(apply(cached));
    }
    let resized = resize_encoded_image(&bytes, &actual, target.width, target.height, max_bytes);
    let Some((encoded, media_type)) = resized
        .filter(|(encoded, _)| !encoded.is_empty())
        .filter(|(encoded, _)| encoded.len() as u64 <= max_attachment_bytes("image/jpeg"))
    else {
        return corrected;
    };
    let estimated_tokens = image_dimensions(&encoded, media_type)
        .map_or(target.estimated_tokens, |(width, height)| {
            estimate_image_tokens(width, height, target.profile)
        });
    let entry = Scaled {
        data: base64(&encoded).into(),
        media_type,
        estimated_tokens,
    };
    cache_set(key, entry.clone());
    Some(apply(entry))
}

/// One picture fitted to the provider; `max_bytes` replaces the limit of the route.
pub fn scale_image_part(
    part: &ImagePart,
    protocol: Protocol,
    model_id: &str,
    max_bytes: Option<usize>,
) -> ImagePart {
    let max_bytes = max_bytes.unwrap_or_else(|| max_image_raw_bytes(protocol, model_id));
    scaled_part(part, protocol, model_id, max_bytes).unwrap_or_else(|| part.clone())
}

struct Route<'a> {
    protocol: Protocol,
    model_id: &'a str,
    max_bytes: usize,
    anthropic: bool,
}

impl Route<'_> {
    /// The message as this route can take it, or nothing when it needs no change. `drop_left`
    /// counts down the oldest pictures that are over the limit of a request.
    fn fit(
        &self,
        message: &UserMessage,
        is_historical: bool,
        drop_left: &mut usize,
    ) -> Result<Option<UserMessage>> {
        let images = message.images.as_deref().unwrap_or_default();
        let mut changed = false;
        let mut kept = Vec::new();
        let mut notes = Vec::new();
        for image in images {
            let label = image.name.as_deref().unwrap_or("image");
            let again = image
                .path
                .as_deref()
                .filter(|path| !path.is_empty())
                .map(|path| format!(" (use read on \"{path}\" to inspect again)"))
                .unwrap_or_default();
            if image.media_type.starts_with("image/") && *drop_left > 0 {
                *drop_left -= 1;
                changed = true;
                notes.push(format!(
                    "[Earlier image \"{label}\" omitted to stay within provider image limit{again}]"
                ));
                continue;
            }
            let scaled = scaled_part(image, self.protocol, self.model_id, self.max_bytes);
            let next = scaled.as_ref().unwrap_or(image);
            if next.media_type.starts_with("image/") {
                if self.anthropic && next.media_type == "image/avif" {
                    if is_historical {
                        changed = true;
                        notes.push(format!(
                            "[Earlier image \"{label}\" omitted: Anthropic does not accept AVIF images{again}]"
                        ));
                        continue;
                    }
                    return Err(Error::invalid(format!(
                        "Anthropic does not accept AVIF images ({label}). Convert it to PNG, JPEG, WebP, or GIF before attaching."
                    )));
                }
                let size = decode(&next.data).map_or(0, |bytes| bytes.len());
                if size > self.max_bytes {
                    let megabytes = |bytes: usize| fl_base::json::to_fixed(bytes as f64 / 1e6, 2);
                    let size = megabytes(size);
                    let limit = megabytes(self.max_bytes);
                    if is_historical {
                        changed = true;
                        notes.push(format!(
                            "[Earlier image \"{label}\" omitted: {size} MB exceeds the {limit} MB provider limit and could not be resized{again}]"
                        ));
                        continue;
                    }
                    return Err(Error::invalid(format!(
                        "Image \"{label}\" ({size} MB) exceeds the {limit} MB provider image limit and could not be resized. Convert or compress it before attaching."
                    )));
                }
            }
            changed |= scaled.is_some();
            kept.push(next.clone());
        }
        if !changed {
            return Ok(None);
        }
        let content = if notes.is_empty() {
            message.content.clone()
        } else {
            std::iter::once(message.content.clone())
                .chain(notes)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        };
        Ok(Some(UserMessage {
            content,
            images: (!kept.is_empty()).then_some(kept),
            ..message.clone()
        }))
    }
}

/// Fits every picture of the request. Past `max_inline_images` the oldest become notes.
pub fn scale_request_images(
    mut request: ModelRequest,
    protocol: Protocol,
    max_inline_images: usize,
) -> Result<ModelRequest> {
    let model_id = request.api_model.as_deref().unwrap_or(&request.model);
    let route = Route {
        protocol,
        model_id,
        max_bytes: max_image_raw_bytes(protocol, model_id),
        anthropic: is_anthropic_image_target(protocol, model_id),
    };
    let mut last_user = None;
    let mut total = 0usize;
    for (index, message) in request.messages.iter().enumerate() {
        let Message::User(message) = message else {
            continue;
        };
        if !message.synthetic && !message.ephemeral {
            last_user = Some(index);
        }
        let images = message.images.iter().flatten();
        total += images
            .filter(|part| part.media_type.starts_with("image/"))
            .count();
    }
    let mut drop_left = total.saturating_sub(max_inline_images);
    let mut fitted = Vec::new();
    for (index, message) in request.messages.iter().enumerate() {
        let Message::User(message) = message else {
            continue;
        };
        if message.images.as_ref().is_none_or(Vec::is_empty) {
            continue;
        }
        let is_historical = last_user.is_some_and(|last| index < last);
        if let Some(next) = route.fit(message, is_historical, &mut drop_left)? {
            fitted.push((index, next));
        }
    }
    if !fitted.is_empty() {
        let messages = Arc::make_mut(&mut request.messages);
        for (index, message) in fitted {
            messages[index] = message.into();
        }
    }
    Ok(request)
}
